// @relation(SPH-TGT-010, SPH-ARCH-V7M-002, SPH-BLD-011, SPH-PORT-017, SPH-SHIM-031, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron task runtime: the code that a separately compiled task image holds besides the task
//! itself (SPH-TGT-010).
//!
//! `SvcSys` is the task interface over the system call instruction (SPH-ARCH-V7M-002). The task
//! reaches the kernel through it only, and holds no kernel address (SPH-BLD-011). `start` sets up
//! the memory of the task and calls its entry function; a return from the entry function and a
//! panic both make the panic system call. [`Region`] is the handle of a peripheral that the task
//! owns (SPH-PORT-041, SPH-PORT-042).
//!
//! The start code, the panic path and the system call instruction build for a target only
//! (`target_os = "none"`), as the target part of an architecture layer does. A host build holds the
//! pure parts, which the host tests reach: the buffer spans, the memory set-up and the handles.
#![cfg_attr(not(test), no_std)]
#![deny(unsafe_code)]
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
    clippy::string_slice,
    clippy::undocumented_unsafe_blocks
)]

mod dma;
mod memory;
mod region;
mod svc;

pub use dma::DmaBuffer;
pub use memory::{Memory, Section, initialise};
pub use region::Region;
#[cfg(target_os = "none")]
pub use svc::{SvcSys, system_call};
pub use svc::{span_of, span_of_mut};

#[cfg(target_os = "none")]
use hs_sophron_task::{Start, Sys, Syscall, Timer};

/// Initialises the memory of the task, then creates its timer handle and its other handles, and
/// runs its entry function with the start kind. `start_word` is the first argument of the entry
/// point, which holds the start kind (SPH-ARCH-V7M-007, SPH-PORT-017). `timer_bit` is the notification
/// bit of the timer (SPH-PORT-013, SPH-BLD-017). A return from the entry function makes the panic
/// system call (SPH-TGT-010).
#[cfg(target_os = "none")]
pub fn start<H, P, E, G>(
    memory: &Memory,
    start_word: u32,
    entry: E,
    timer_bit: u32,
    handles: G,
) -> !
where
    E: FnOnce(&SvcSys, Start, Timer<SvcSys>, TaskHandles<H, P>),
    G: FnOnce() -> TaskHandles<H, P>,
{
    initialise(&memory.data, &memory.bss);
    let sys = SvcSys::new();
    let timer = Timer::from_start_code(SvcSys::new(), timer_bit);
    entry(&sys, Start::of_word(start_word), timer, handles());
    fail(&sys)
}

/// The handles that the start code gives a task: those of its cells, rings and peers, and those of
/// its peripherals and devices (SPH-PORT-041).
pub struct TaskHandles<H, P> {
    /// The handles of the cells, the rings and the peers.
    pub cells: H,
    /// The handles of the peripherals, the devices and the pin grants.
    pub peripherals: P,
}

/// Makes the panic system call from code that holds no task interface, for example the panic
/// handler of a task image (SPH-TGT-010).
#[cfg(target_os = "none")]
pub fn abort() -> ! {
    fail(&SvcSys::new())
}

/// Makes the panic system call. The kernel does not return from it; the loop only satisfies the
/// type.
#[cfg(target_os = "none")]
pub fn fail(sys: &SvcSys) -> ! {
    // HA-ALLOW(HA-BOUNDED-LOOP): the panic call does not return; the loop only satisfies the type.
    loop {
        let _ = sys.call(Syscall::Panic);
    }
}
