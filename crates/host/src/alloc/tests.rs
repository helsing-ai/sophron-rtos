// @relation(SPH-HOST-014, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the allocator that holds the park signal back (SPH-HOST-014).

use super::NoPark;
use crate::preempt::{self, SignalGuard};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

/// Tells whether the park signal is blocked on the calling thread.
fn park_signal_blocked() -> bool {
    // SAFETY: a zeroed sigset_t is a valid output of pthread_sigmask; a null set only reads the mask.
    unsafe {
        let mut current: libc::sigset_t = std::mem::zeroed();
        libc::pthread_sigmask(libc::SIG_BLOCK, std::ptr::null(), &raw mut current);
        libc::sigismember(&raw const current, libc::SIGUSR1) == 1
    }
}

/// An allocator that counts its calls, and the calls in which the park signal was not blocked.
struct Probe {
    calls: AtomicU32,
    unblocked: AtomicU32,
}

impl Probe {
    const fn new() -> Probe {
        Probe {
            calls: AtomicU32::new(0),
            unblocked: AtomicU32::new(0),
        }
    }

    fn record(&self) {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if !park_signal_blocked() {
            self.unblocked.fetch_add(1, Ordering::SeqCst);
        }
    }
}

// SAFETY: each method calls the same method of the system allocator with the same arguments.
unsafe impl GlobalAlloc for Probe {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.record();
        // SAFETY: the caller keeps the contract of `GlobalAlloc::alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        self.record();
        // SAFETY: the caller keeps the contract of `GlobalAlloc::dealloc`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        self.record();
        // SAFETY: the caller keeps the contract of `GlobalAlloc::alloc_zeroed`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        self.record();
        // SAFETY: the caller keeps the contract of `GlobalAlloc::realloc`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

/// Calls each method of `allocator` one time.
fn call_each_method(allocator: &impl GlobalAlloc) {
    let layout = Layout::from_size_align(64, 8).expect("a valid layout");
    // SAFETY: the layout has a size above zero, and each pointer goes back with its layout.
    unsafe {
        let first = allocator.alloc(layout);
        assert!(!first.is_null(), "the allocation succeeds");
        let grown = allocator.realloc(first, layout, 128);
        assert!(!grown.is_null(), "the reallocation succeeds");
        allocator.dealloc(
            grown,
            Layout::from_size_align(128, 8).expect("a valid layout"),
        );
        let zeroed = allocator.alloc_zeroed(layout);
        assert!(!zeroed.is_null(), "the zeroed allocation succeeds");
        allocator.dealloc(zeroed, layout);
    }
}

#[test]
fn each_call_of_the_allocator_runs_with_the_park_signal_blocked() {
    let allocator = NoPark(Probe::new());
    assert!(
        !park_signal_blocked(),
        "the test thread starts in task code"
    );
    call_each_method(&allocator);
    assert_eq!(allocator.0.calls.load(Ordering::SeqCst), 5);
    assert_eq!(
        allocator.0.unblocked.load(Ordering::SeqCst),
        0,
        "no call runs with the park signal unblocked"
    );
    assert!(
        !park_signal_blocked(),
        "the park signal is unblocked again when the allocator returns"
    );
}

#[test]
fn an_allocation_in_the_port_keeps_the_park_signal_blocked() {
    let allocator = NoPark(Probe::new());
    let _port = SignalGuard::block();
    call_each_method(&allocator);
    assert!(
        park_signal_blocked(),
        "the allocator restores the mask of the port, in which the park signal is blocked"
    );
}

/// The slot of the thread of the test of a park during an allocation.
static SLOT: AtomicUsize = AtomicUsize::new(usize::MAX);
/// Set when the thread executed task code when the inner allocator returned.
static EXECUTING_IN_ALLOCATOR: AtomicBool = AtomicBool::new(false);
/// Set when the inner allocator is about to request the park.
static REQUESTED: AtomicBool = AtomicBool::new(false);

/// An allocator that requests the park of its own thread inside the allocation.
struct Parking;

// SAFETY: each method calls the same method of the system allocator with the same arguments.
unsafe impl GlobalAlloc for Parking {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let slot = SLOT.load(Ordering::SeqCst);
        // Set before the request: a thread that parked inside the allocator would not set it, and
        // the test would wait for ever instead of failing.
        REQUESTED.store(true, Ordering::SeqCst);
        preempt::request_park(slot);
        // SAFETY: the caller keeps the contract of `GlobalAlloc::alloc`.
        let memory = unsafe { System.alloc(layout) };
        EXECUTING_IN_ALLOCATOR.store(preempt::is_executing(slot), Ordering::SeqCst);
        memory
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller keeps the contract of `GlobalAlloc::dealloc`.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[test]
fn a_park_requested_in_the_allocator_parks_the_thread_when_the_allocator_returns() {
    let thread = std::thread::spawn(|| {
        let slot = preempt::claim();
        SLOT.store(slot, Ordering::SeqCst);
        preempt::set_in_port(slot, false);
        preempt::unblock();
        let allocator = NoPark(Parking);
        let layout = Layout::from_size_align(64, 8).expect("a valid layout");
        // SAFETY: the layout has a size above zero, and the pointer goes back with its layout.
        unsafe {
            let memory = allocator.alloc(layout);
            assert!(!memory.is_null(), "the allocation succeeds");
            allocator.dealloc(memory, layout);
        }
        preempt::set_in_port(slot, true);
        slot
    });
    while !REQUESTED.load(Ordering::SeqCst) {
        std::thread::yield_now();
    }
    let slot = SLOT.load(Ordering::SeqCst);
    while preempt::is_executing(slot) {
        std::thread::yield_now();
    }
    assert!(
        preempt::is_parked(slot),
        "the thread parked when the allocator returned, and did not run on into the port"
    );
    assert!(
        EXECUTING_IN_ALLOCATOR.load(Ordering::SeqCst),
        "the thread did not park inside the allocator"
    );
    preempt::resume(slot);
    let slot = thread.join().expect("the thread ends");
    preempt::release(slot);
}
