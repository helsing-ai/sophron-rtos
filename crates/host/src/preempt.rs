// @relation(SPH-HOST-001, SPH-HOST-003, SPH-HOST-014, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Asynchronous preemption of a task thread with a signal (SPH-HOST-003).
//!
//! Each task thread claims a park slot. To preempt a thread, the port sets the slot's park request
//! and sends `SIGUSR1`. The handler parks the thread in a blocking `read` on the slot's pipe. To
//! resume it, the port clears the request and writes one byte. `read`, `write` and atomic
//! operations are async-signal-safe.
//!
//! A thread blocks `SIGUSR1` while it is in the port (a system call, a log record, a fault
//! report). The port never parks a thread there: a signal sent then stays pending, and the port
//! clears the request before the thread returns to task code.
//!
//! The global allocator of the process blocks `SIGUSR1` in each call, so a thread never parks
//! while it holds a lock of that allocator (SPH-HOST-014). Task code on the host shall not take
//! another process-wide lock, and shall not call a function of the C library that allocates memory
//! for itself, such as a name lookup: a thread parked while it holds such a lock blocks each thread
//! that takes it next.

use std::sync::Once;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};

/// The number of park slots in the process. A thread parked for ever keeps its slot.
const SLOT_COUNT: usize = 1024;

/// The park state of one thread.
struct ParkSlot {
    owner: AtomicUsize,
    park_requested: AtomicBool,
    parked: AtomicBool,
    in_port: AtomicBool,
    read_fd: AtomicI32,
    write_fd: AtomicI32,
}

impl ParkSlot {
    const fn new() -> Self {
        ParkSlot {
            owner: AtomicUsize::new(0),
            park_requested: AtomicBool::new(false),
            parked: AtomicBool::new(false),
            in_port: AtomicBool::new(true),
            read_fd: AtomicI32::new(-1),
            write_fd: AtomicI32::new(-1),
        }
    }
}

static SLOTS: [ParkSlot; SLOT_COUNT] = [const { ParkSlot::new() }; SLOT_COUNT];
static INSTALL: Once = Once::new();

fn thread_id() -> usize {
    // SAFETY: pthread_self has no precondition and is async-signal-safe in practice on macOS and
    // glibc; it reads the thread pointer.
    let id = unsafe { libc::pthread_self() };
    id as usize
}

#[cfg(target_os = "macos")]
fn errno_location() -> *mut libc::c_int {
    // SAFETY: __error has no precondition; it gives the address of the thread's errno.
    unsafe { libc::__error() }
}

#[cfg(target_os = "linux")]
fn errno_location() -> *mut libc::c_int {
    // SAFETY: __errno_location has no precondition; it gives the address of the thread's errno.
    unsafe { libc::__errno_location() }
}

extern "C" fn on_park(_signal: libc::c_int) {
    let errno = errno_location();
    // SAFETY: errno_location gives a valid pointer to this thread's errno.
    let saved_errno = unsafe { *errno };
    let me = thread_id();
    for slot in &SLOTS {
        if slot.owner.load(Ordering::Acquire) != me {
            continue;
        }
        park_here(slot);
        break;
    }
    // SAFETY: as above; restoring errno keeps the interrupted code's view of it.
    unsafe { *errno = saved_errno };
}

fn park_here(slot: &ParkSlot) {
    if !slot.park_requested.load(Ordering::SeqCst) {
        return;
    }
    slot.parked.store(true, Ordering::SeqCst);
    let fd = slot.read_fd.load(Ordering::Acquire);
    let mut byte = 0u8;
    while slot.park_requested.load(Ordering::SeqCst) {
        // SAFETY: fd is the read end of this slot's pipe; byte is a valid one-byte buffer.
        let _ = unsafe { libc::read(fd, (&raw mut byte).cast(), 1) };
    }
    slot.parked.store(false, Ordering::SeqCst);
}

fn install() {
    INSTALL.call_once(|| {
        // SAFETY: a zeroed sigaction is a valid initial value; the fields are set below.
        let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
        action.sa_sigaction = on_park as extern "C" fn(libc::c_int) as usize;
        action.sa_flags = libc::SA_RESTART;
        // SAFETY: action is initialised and on_park is async-signal-safe.
        let installed =
            unsafe { libc::sigaction(libc::SIGUSR1, &raw const action, std::ptr::null_mut()) };
        assert_eq!(installed, 0, "install the SIGUSR1 handler");
    });
}

/// Claims a park slot for the calling thread. The thread starts in the port.
pub fn claim() -> usize {
    install();
    let mut fds = [0 as libc::c_int; 2];
    // SAFETY: fds is a valid array of two descriptors for pipe to fill.
    let piped = unsafe { libc::pipe(fds.as_mut_ptr()) };
    assert_eq!(piped, 0, "create the park pipe");
    let [read_fd, write_fd] = fds;
    // SAFETY: write_fd is a descriptor that pipe just created.
    let flagged = unsafe { libc::fcntl(write_fd, libc::F_SETFL, libc::O_NONBLOCK) };
    assert_eq!(flagged, 0, "make the park pipe write end non-blocking");
    let me = thread_id();
    for (index, slot) in SLOTS.iter().enumerate() {
        let claimed = slot
            .owner
            .compare_exchange(0, me, Ordering::AcqRel, Ordering::Acquire)
            .is_ok();
        if claimed {
            slot.park_requested.store(false, Ordering::SeqCst);
            slot.parked.store(false, Ordering::SeqCst);
            slot.in_port.store(true, Ordering::SeqCst);
            slot.read_fd.store(read_fd, Ordering::Release);
            slot.write_fd.store(write_fd, Ordering::Release);
            return index;
        }
    }
    panic!("all {SLOT_COUNT} park slots are in use");
}

/// Releases the slot of a thread that ends.
pub fn release(index: usize) {
    let slot = &SLOTS[index];
    slot.park_requested.store(false, Ordering::SeqCst);
    // SAFETY: both descriptors belong to this slot and no other code uses them after release.
    unsafe {
        libc::close(slot.read_fd.swap(-1, Ordering::AcqRel));
        libc::close(slot.write_fd.swap(-1, Ordering::AcqRel));
    }
    slot.owner.store(0, Ordering::Release);
}

/// Marks the thread of a slot as in the port, or back in task code.
pub fn set_in_port(index: usize, in_port: bool) {
    SLOTS[index].in_port.store(in_port, Ordering::SeqCst);
}

/// Tells whether the thread of a slot executes task code.
pub fn is_executing(index: usize) -> bool {
    let slot = &SLOTS[index];
    let in_port = slot.in_port.load(Ordering::SeqCst);
    let parked = slot.parked.load(Ordering::SeqCst);
    !in_port && !parked
}

/// Tells whether the thread of a slot is parked in the signal handler.
#[cfg(test)]
pub fn is_parked(index: usize) -> bool {
    SLOTS[index].parked.load(Ordering::SeqCst)
}

/// Parks the thread of a slot, and waits until it is parked or has entered the port.
pub fn park(index: usize) {
    request_park(index);
    while is_executing(index) {
        std::thread::yield_now();
    }
}

/// Requests the park of the thread of a slot, and sends it the park signal. The thread parks when
/// the signal reaches it in task code.
pub fn request_park(index: usize) {
    let slot = &SLOTS[index];
    slot.park_requested.store(true, Ordering::SeqCst);
    let owner = slot.owner.load(Ordering::Acquire);
    // SAFETY: owner is the pthread id of a live thread that holds this slot.
    let sent = unsafe { libc::pthread_kill(owner as libc::pthread_t, libc::SIGUSR1) };
    assert_eq!(sent, 0, "send the park signal");
}

/// Clears the park request of a slot, and wakes the thread when it is parked.
pub fn resume(index: usize) {
    let slot = &SLOTS[index];
    slot.park_requested.store(false, Ordering::SeqCst);
    if !slot.parked.load(Ordering::SeqCst) {
        return;
    }
    let byte = 1u8;
    let fd = slot.write_fd.load(Ordering::Acquire);
    // SAFETY: fd is the non-blocking write end of this slot's pipe; byte is a valid buffer.
    let _ = unsafe { libc::write(fd, (&raw const byte).cast(), 1) };
}

/// Unblocks `SIGUSR1` on the calling thread.
///
/// A new thread inherits the signal mask of the thread that creates it. The port creates a
/// restarted task thread inside a system call, where `SIGUSR1` is blocked, so each task thread
/// unblocks it explicitly when it starts.
pub fn unblock() {
    // SAFETY: a zeroed sigset_t is a valid input to sigemptyset; the set is initialised before use.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&raw mut set);
        libc::sigaddset(&raw mut set, libc::SIGUSR1);
        libc::pthread_sigmask(libc::SIG_UNBLOCK, &raw const set, std::ptr::null_mut());
    }
}

/// Blocks `SIGUSR1` on the calling thread until the guard drops.
pub struct SignalGuard {
    previous: libc::sigset_t,
}

impl SignalGuard {
    /// Blocks the park signal.
    pub fn block() -> SignalGuard {
        // SAFETY: zeroed sigset_t values are valid inputs to sigemptyset and outputs of
        // pthread_sigmask.
        unsafe {
            let mut set: libc::sigset_t = std::mem::zeroed();
            let mut previous: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&raw mut set);
            libc::sigaddset(&raw mut set, libc::SIGUSR1);
            libc::pthread_sigmask(libc::SIG_BLOCK, &raw const set, &raw mut previous);
            SignalGuard { previous }
        }
    }
}

impl Drop for SignalGuard {
    fn drop(&mut self) {
        // SAFETY: previous holds the mask that pthread_sigmask gave when the guard was created.
        unsafe {
            libc::pthread_sigmask(
                libc::SIG_SETMASK,
                &raw const self.previous,
                std::ptr::null_mut(),
            );
        }
    }
}
