// @relation(SPH-ARCH-V8M-002, SPH-ARCH-V8M-004, SPH-ARCH-V8M-016, SPH-ARCH-ARM-001, SPH-ARCH-V8M-005, SPH-ARCH-V8M-009, SPH-ARCH-V8M-008, SPH-SHIM-030, SPH-SHIM-032, SPH-SHIM-033, SPH-SHIM-038, SPH-SHIM-036, SPH-SHIM-037, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The exception frames and the saved context of a task (SPH-ARCH-V8M-004, SPH-ARCH-V8M-008).
//!
//! On an exception entry, the processor pushes r0 to r3, r12, the link register, the return address
//! and xPSR onto the stack of the task, and in the hard-float variant also s0 to s15 and FPSCR of a
//! task that used the floating-point unit. The architecture layer saves r4 to r11, the process stack
//! pointer, the CONTROL value, the process stack limit and the EXC_RETURN value in kernel memory, and
//! in the hard-float variant also s16 to s31 (SPH-ARCH-V8M-004, SPH-ARCH-V8M-016). The soft-float
//! variant leaves the floating-point unit disabled, so no frame of it holds floating-point state.
//!
//! Each EXC_RETURN value is a Secure one (SPH-ARCH-V8M-001): ES, S and DCRS set. The processor then
//! stacks no callee-saved registers on an exception entry, and the trap entry saves them.

use crate::fault::Origin;

/// The number of words in a basic exception frame.
pub const BASIC_FRAME_WORDS: usize = 8;
/// The size in bytes of the first context of a task: one basic exception frame (SPH-ARCH-V8M-008).
pub const FIRST_FRAME_BYTES: u32 = 32;

/// EXC_RETURN: return to Secure thread mode, process stack, no floating-point state, the
/// callee-saved registers not on the stack (S, DCRS, FType, Mode, SPSel and ES set).
pub const EXC_RETURN_THREAD_PSP: u32 = 0xFFFF_FF7D;
/// EXC_RETURN bit 2: the exception was taken from the process stack.
const EXC_RETURN_SPSEL: u32 = 1 << 2;
/// EXC_RETURN bit 3: the exception was taken from thread mode.
const EXC_RETURN_THREAD: u32 = 1 << 3;
/// EXC_RETURN bit 4: zero when the frame holds floating-point state.
pub const EXC_RETURN_NO_FP: u32 = 1 << 4;

/// CONTROL.nPRIV: thread mode executes unprivileged (SPH-ARCH-V8M-002).
pub const CONTROL_UNPRIVILEGED: u32 = 1;

/// xPSR with only the Thumb bit set, for the first context of a task.
pub const XPSR_THUMB: u32 = 1 << 24;
/// The link register value of the first context. A return from the entry function branches to this
/// address, which is not executable in any task region, so the return faults (SPH-ARCH-V8M-008).
pub const FAULTING_RETURN: u32 = 0xFFFF_FFFF;

/// Gives the origin of an exception from its EXC_RETURN value: a task when the exception was taken
/// from thread mode on the process stack, privileged code otherwise (SPH-ARCH-V8M-002, SPH-ARCH-V8M-005).
pub fn origin_of(exc_return: u32) -> Origin {
    let thread = exc_return & EXC_RETURN_THREAD != 0;
    let process_stack = exc_return & EXC_RETURN_SPSEL != 0;
    if thread && process_stack {
        return Origin::Task;
    }
    Origin::Privileged
}

/// Gives the basic exception frame of the first context of a task: r0 the start kind
/// (SPH-ARCH-V8M-008), every other register zero, the link register a faulting address, the return address
/// the entry point with bit 0 clear, and xPSR in Thumb state (SPH-ARCH-V8M-008). The words are in the
/// order of the frame from its lowest address: r0, r1, r2, r3, r12, the link register, the return
/// address and xPSR.
pub fn first_frame(entry: u32, start: u32) -> [u32; BASIC_FRAME_WORDS] {
    [start, 0, 0, 0, 0, FAULTING_RETURN, entry & !1, XPSR_THUMB]
}

/// The saved context of a task in kernel memory in the soft-float variant. The trap entry stores the
/// callee-saved registers here, and the return to a task loads them (SPH-ARCH-V8M-003,
/// SPH-ARCH-V8M-004). The trap entry stores the fields in this order with two store-multiple
/// instructions, so the order is part of the layout.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoftFloatContext {
    /// Registers r4 to r11. They hold the system call words and the result words (SPH-ARCH-V8M-003).
    pub r4_r11: [u32; 8],
    /// The process stack pointer of the task.
    pub psp: u32,
    /// The CONTROL value of thread mode: unprivileged for a task, privileged for the idle context.
    pub control: u32,
    /// The process stack limit of the task: the base of its stack (SPH-ARCH-V8M-009).
    pub psplim: u32,
    /// The EXC_RETURN value that resumes the task.
    pub exc_return: u32,
}

impl SoftFloatContext {
    /// A privileged context that holds no value: the idle context before its first trap.
    pub const EMPTY: SoftFloatContext = SoftFloatContext {
        r4_r11: [0; 8],
        psp: 0,
        control: 0,
        psplim: 0,
        exc_return: EXC_RETURN_THREAD_PSP,
    };

    /// Gives the context of a task that starts at its entry point: the process stack pointer at the
    /// first frame below `stack_top`, the stack limit at `stack_base`, the integer registers zero,
    /// and unprivileged (SPH-ARCH-V8M-002, SPH-ARCH-V8M-009, SPH-ARCH-V8M-008).
    pub fn first(stack_base: u32, stack_top: u32) -> SoftFloatContext {
        SoftFloatContext {
            psp: stack_top.saturating_sub(FIRST_FRAME_BYTES),
            control: CONTROL_UNPRIVILEGED,
            psplim: stack_base,
            ..SoftFloatContext::EMPTY
        }
    }
}

/// The saved context of a task in kernel memory in the hard-float variant: the fields of
/// [`SoftFloatContext`], then s16 to s31. The trap entry stores s16 to s31 after EXC_RETURN with a
/// third store-multiple instruction when bit 4 of EXC_RETURN is zero (SPH-ARCH-V8M-016).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HardFloatContext {
    /// Registers r4 to r11. They hold the system call words and the result words (SPH-ARCH-V8M-003).
    pub r4_r11: [u32; 8],
    /// The process stack pointer of the task.
    pub psp: u32,
    /// The CONTROL value of thread mode, with FPCA and SFPA of a task that used the floating-point
    /// unit.
    pub control: u32,
    /// The process stack limit of the task: the base of its stack (SPH-ARCH-V8M-009).
    pub psplim: u32,
    /// The EXC_RETURN value that resumes the task.
    pub exc_return: u32,
    /// Registers s16 to s31, valid when bit 4 of `exc_return` is zero.
    pub s16_s31: [u32; 16],
}

impl HardFloatContext {
    /// A privileged context that holds no value: the idle context before its first trap.
    pub const EMPTY: HardFloatContext = HardFloatContext {
        r4_r11: [0; 8],
        psp: 0,
        control: 0,
        psplim: 0,
        exc_return: EXC_RETURN_THREAD_PSP,
        s16_s31: [0; 16],
    };

    /// Gives the context of a task that starts at its entry point, as [`SoftFloatContext::first`]
    /// does. The context has no floating-point frame, so the trap entry writes zero to the
    /// floating-point registers before the task runs (SPH-ARCH-V8M-016).
    pub fn first(stack_base: u32, stack_top: u32) -> HardFloatContext {
        HardFloatContext {
            psp: stack_top.saturating_sub(FIRST_FRAME_BYTES),
            control: CONTROL_UNPRIVILEGED,
            psplim: stack_base,
            ..HardFloatContext::EMPTY
        }
    }
}

/// The saved context of the variant that the floating-point ABI of the target selects
/// (SPH-ARCH-ARM-001).
#[cfg(not(target_abi = "eabihf"))]
pub type SavedContext = SoftFloatContext;
/// The saved context of the variant that the floating-point ABI of the target selects
/// (SPH-ARCH-ARM-001).
#[cfg(target_abi = "eabihf")]
pub type SavedContext = HardFloatContext;
