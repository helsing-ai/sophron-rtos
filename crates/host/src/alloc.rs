// @relation(SPH-HOST-014, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The global memory allocator of each process that links the host port (SPH-HOST-014). It serves
//! each allocation of Rust code; a function of the C library that allocates for itself does not use
//! it, so task code on the host does not call one.
//!
//! The port parks a task thread with a signal at any point of its code (SPH-HOST-003). A thread
//! that parked inside the allocator would keep a lock of the allocator, and each other thread that
//! allocates would wait for it, also the thread that holds the kernel lock and alone can resume
//! it. The allocator of the process therefore blocks the park signal while a thread executes in
//! it. A park that the port requests in that time stays pending, and the thread parks when the
//! allocator returns.

use crate::preempt::SignalGuard;
use std::alloc::{GlobalAlloc, Layout, System};

/// An allocator that blocks the park signal while a thread executes in the inner allocator.
struct NoPark<A>(A);

// SAFETY: each method calls the same method of the inner allocator with the same arguments, so it
// keeps the contract of the inner allocator. The signal mask does not change the memory that the
// inner allocator gives.
unsafe impl<A: GlobalAlloc> GlobalAlloc for NoPark<A> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _guard = SignalGuard::block();
        // SAFETY: the caller keeps the contract of `GlobalAlloc::alloc`.
        unsafe { self.0.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let _guard = SignalGuard::block();
        // SAFETY: the caller keeps the contract of `GlobalAlloc::dealloc`, and the inner allocator
        // gave `ptr`.
        unsafe { self.0.dealloc(ptr, layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let _guard = SignalGuard::block();
        // SAFETY: the caller keeps the contract of `GlobalAlloc::alloc_zeroed`.
        unsafe { self.0.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let _guard = SignalGuard::block();
        // SAFETY: the caller keeps the contract of `GlobalAlloc::realloc`, and the inner allocator
        // gave `ptr`.
        unsafe { self.0.realloc(ptr, layout, new_size) }
    }
}

/// The allocator of each process that links the host port: the allocator of the operating system,
/// with the park signal blocked in each call.
#[global_allocator]
static ALLOCATOR: NoPark<System> = NoPark(System);

#[cfg(test)]
mod tests;
