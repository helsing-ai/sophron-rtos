// @relation(SPH-ARCH-V7M-001, SPH-ARCH-V7M-003, SPH-ARCH-V7M-004, SPH-ARCH-V7M-007, SPH-SHIM-030, SPH-SHIM-032, SPH-SHIM-033, SPH-SHIM-036, SPH-SHIM-037, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The exception frames and the saved context of a task (SPH-ARCH-V7M-003, SPH-ARCH-V7M-007).
//!
//! On an exception entry, the processor pushes r0 to r3, r12, the link register, the return address
//! and xPSR onto the stack of the task. When the task used the floating-point unit, it also pushes
//! s0 to s15 and FPSCR. The architecture layer saves r4 to r11, the process stack pointer, the
//! CONTROL value, the EXC_RETURN value and s16 to s31 in kernel memory.

use crate::fault::Origin;

/// The number of words in a basic exception frame.
pub const BASIC_FRAME_WORDS: usize = 8;
/// The size in bytes of the first context of a task: one basic exception frame (SPH-ARCH-V7M-007).
pub const FIRST_FRAME_BYTES: u32 = 32;

/// EXC_RETURN: return to thread mode, process stack, no floating-point state.
pub const EXC_RETURN_THREAD_PSP: u32 = 0xFFFF_FFFD;
/// EXC_RETURN bit 2: the exception was taken from the process stack.
const EXC_RETURN_SPSEL: u32 = 1 << 2;
/// EXC_RETURN bit 3: the exception was taken from thread mode.
const EXC_RETURN_THREAD: u32 = 1 << 3;
/// EXC_RETURN bit 4: zero when the frame holds floating-point state.
pub const EXC_RETURN_NO_FP: u32 = 1 << 4;

/// CONTROL.nPRIV: thread mode executes unprivileged (SPH-ARCH-V7M-001).
pub const CONTROL_UNPRIVILEGED: u32 = 1;

/// xPSR with only the Thumb bit set, for the first context of a task.
pub const XPSR_THUMB: u32 = 1 << 24;
/// The link register value of the first context. A return from the entry function branches to this
/// address, which is not executable in any task region, so the return faults (SPH-ARCH-V7M-007).
pub const FAULTING_RETURN: u32 = 0xFFFF_FFFF;

/// Gives the origin of an exception from its EXC_RETURN value: a task when the exception was taken
/// from thread mode on the process stack, privileged code otherwise (SPH-ARCH-V7M-001, SPH-ARCH-V7M-004).
pub fn origin_of(exc_return: u32) -> Origin {
    let thread = exc_return & EXC_RETURN_THREAD != 0;
    let process_stack = exc_return & EXC_RETURN_SPSEL != 0;
    if thread && process_stack {
        return Origin::Task;
    }
    Origin::Privileged
}

/// Gives the basic exception frame of the first context of a task: r0 the start kind
/// (SPH-ARCH-V7M-007), every other register zero, the link register a faulting address, the return address
/// the entry point with bit 0 clear, and xPSR in Thumb state (SPH-ARCH-V7M-007). The words are in the
/// order of the frame from its lowest address: r0, r1, r2, r3, r12, the link register, the return
/// address and xPSR.
pub fn first_frame(entry: u32, start: u32) -> [u32; BASIC_FRAME_WORDS] {
    [start, 0, 0, 0, 0, FAULTING_RETURN, entry & !1, XPSR_THUMB]
}

/// The saved context of a task in kernel memory. The trap entry stores the callee-saved registers
/// here, and the return to a task loads them (SPH-ARCH-V7M-002, SPH-ARCH-V7M-003). The trap entry stores the
/// fields in this order with two store-multiple instructions, so the order is part of the layout.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedContext {
    /// Registers r4 to r11. They hold the system call words and the result words (SPH-ARCH-V7M-002).
    pub r4_r11: [u32; 8],
    /// The process stack pointer of the task.
    pub psp: u32,
    /// The CONTROL value of thread mode: unprivileged for a task, privileged for the idle context.
    pub control: u32,
    /// The EXC_RETURN value that resumes the task.
    pub exc_return: u32,
    /// Registers s16 to s31, valid when bit 4 of `exc_return` is zero.
    pub s16_s31: [u32; 16],
}

impl SavedContext {
    /// A privileged context that holds no value: the idle context before its first trap.
    pub const EMPTY: SavedContext = SavedContext {
        r4_r11: [0; 8],
        psp: 0,
        control: 0,
        exc_return: EXC_RETURN_THREAD_PSP,
        s16_s31: [0; 16],
    };

    /// Gives the context of a task that starts at its entry point: the process stack pointer at the
    /// first frame below `stack_top`, the integer registers zero, unprivileged, and no
    /// floating-point state (SPH-ARCH-V7M-001, SPH-ARCH-V7M-007).
    pub fn first(stack_top: u32) -> SavedContext {
        SavedContext {
            psp: stack_top.saturating_sub(FIRST_FRAME_BYTES),
            control: CONTROL_UNPRIVILEGED,
            ..SavedContext::EMPTY
        }
    }
}
