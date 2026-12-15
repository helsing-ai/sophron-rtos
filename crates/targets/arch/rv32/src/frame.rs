// @relation(SPH-ARCH-RV32-003, SPH-ARCH-RV32-007, SPH-SHIM-032, SPH-SHIM-036, SPH-SHIM-037, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The saved context of a task (SPH-ARCH-RV32-003) and its first value (SPH-ARCH-RV32-007).
//!
//! The trap entry stores the 31 general-purpose registers x1 to x31, mepc and mstatus of the
//! interrupted context in this order. With no floating-point unit, these are the complete register
//! state (SPH-SHIM-032). The order is part of the layout: the trap entry stores and loads the fields
//! by their offsets.

/// The number of general-purpose registers in a context: x1 to x31. x0 is zero.
pub const GPR_WORDS: usize = 31;
/// The index in [`SavedContext::gprs`] of sp (x2).
pub const SP: usize = 1;
/// The index of ra (x1).
pub const RA: usize = 0;
/// The index of a0 (x10): the first argument and the first call word.
pub const A0: usize = 9;
/// The number of call words, in a0 to a7 (SPH-ARCH-RV32-002).
pub const CALL_WORDS: usize = 8;
/// The return address of the first context. A return from the entry function jumps to this address,
/// which no task region makes executable, so the return gives an instruction access fault
/// (SPH-ARCH-RV32-007).
pub const FAULTING_RETURN: u32 = 0xFFFF_FFFC;
/// The byte offsets of mepc and mstatus in a context, for the trap entry.
pub const MEPC_OFFSET: usize = 4 * GPR_WORDS;
/// The byte offset of mstatus.
pub const MSTATUS_OFFSET: usize = 4 * GPR_WORDS + 4;

/// The saved context of a task, or of the idle context, in kernel memory.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedContext {
    /// x1 to x31.
    pub gprs: [u32; GPR_WORDS],
    /// The address where the context resumes.
    pub mepc: u32,
    /// The mstatus value of the return: MPP and MPIE select the mode and the interrupts.
    pub mstatus: u32,
}

impl SavedContext {
    /// A context that holds no value.
    pub const EMPTY: SavedContext = SavedContext {
        gprs: [0; GPR_WORDS],
        mepc: 0,
        mstatus: 0,
    };

    /// Gives the context of a task that starts at `entry`: sp at `stack_top`, a0 the start kind, ra a
    /// faulting address, each other register zero, and a return to user mode with interrupts enabled
    /// (SPH-ARCH-RV32-007, SPH-ARCH-RV32-003).
    pub fn first(entry: u32, stack_top: u32, start: u32) -> SavedContext {
        let mut gprs = [0; GPR_WORDS];
        if let Some(sp) = gprs.get_mut(SP) {
            *sp = stack_top;
        }
        if let Some(ra) = gprs.get_mut(RA) {
            *ra = FAULTING_RETURN;
        }
        if let Some(a0) = gprs.get_mut(A0) {
            *a0 = start;
        }
        SavedContext {
            gprs,
            mepc: entry,
            mstatus: crate::trap::return_to_task(0),
        }
    }

    /// Gives the call words of the context: a0 to a7 (SPH-ARCH-RV32-002).
    pub fn call_words(&self) -> [u32; CALL_WORDS] {
        let mut words = [0; CALL_WORDS];
        for (word, register) in words.iter_mut().zip(self.gprs.iter().skip(A0)) {
            *word = *register;
        }
        words
    }

    /// Writes the result words into a0 to a7 (SPH-ARCH-RV32-002). The trap entry moved mepc past the
    /// `ecall` when the task made the call, so the task resumes at the next instruction whenever the
    /// result comes, after a block too.
    pub fn write_result(&mut self, words: &[u32; CALL_WORDS]) {
        for (register, word) in self.gprs.iter_mut().skip(A0).zip(words.iter()) {
            *register = *word;
        }
    }
}

#[cfg(test)]
mod tests;
