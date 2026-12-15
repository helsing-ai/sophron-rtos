// @relation(SPH-ARCH-V7M-002, SPH-ARCH-RV32-002, SPH-SHIM-015, SPH-BLD-011, SPH-SHIM-031, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The task interface over the system call instruction (SPH-ARCH-V7M-002, SPH-ARCH-RV32-002).
//!
//! On Arm, the call words go in registers r4 to r11, and the result words come back in the same
//! registers. The compiler does not let inline assembly name r6, r7 or r11, so a naked function
//! loads and stores the eight registers around the instruction. On RISC-V, the call words go in a0
//! to a7 with `ecall`, and the result words come back in a0 to a7.
//!
//! A host build holds no system call instruction. It holds the buffer spans and the decode of the
//! result words, which the host tests reach; `SvcSys` and `system_call` build for a target only.

#[cfg(target_os = "none")]
use hs_sophron_task::{CallWords, Sys, Syscall, encode_call};
use hs_sophron_task::{MAX_PAYLOAD, Span};
#[cfg(any(test, target_os = "none"))]
use hs_sophron_task::{ReturnWords, SyscallReturn, decode_return};

/// The task interface of a task image. It holds no state: the start code creates one for the entry
/// function and one inside the timer handle (SPH-PORT-015).
#[cfg(target_os = "none")]
pub struct SvcSys {
    _private: (),
}

#[cfg(target_os = "none")]
impl SvcSys {
    /// Creates the task interface. Only the start code calls this.
    pub(crate) fn new() -> SvcSys {
        SvcSys { _private: () }
    }
}

/// Gives the span of a buffer that the task reads. A buffer longer than [`MAX_PAYLOAD`] gives a
/// length of 65 535, so that the kernel faults the caller (SPH-KRN-070).
pub fn span_of(buffer: &[u8]) -> Span {
    Span {
        addr: address_of(buffer.as_ptr()),
        len: length_of(buffer.len()),
    }
}

/// Gives the span of a buffer that the task writes.
pub fn span_of_mut(buffer: &mut [u8]) -> Span {
    Span {
        addr: address_of(buffer.as_mut_ptr().cast_const()),
        len: length_of(buffer.len()),
    }
}

fn length_of(len: usize) -> u16 {
    let bounded = len <= MAX_PAYLOAD;
    if !bounded {
        return u16::MAX;
    }
    u16::try_from(len).unwrap_or(u16::MAX)
}

/// Gives the address of a pointer as a 32-bit value. On a 32-bit target the address is exact; on a
/// host build the value is only used by the encoding tests.
fn address_of(pointer: *const u8) -> u32 {
    let address = pointer.addr();
    u32::try_from(address).unwrap_or(u32::MAX)
}

/// Gives the result of the result words of a system call (SPH-SHIM-015). Words that decode to no
/// result give `Done`.
#[cfg(any(test, target_os = "none"))]
pub(crate) fn result_of(words: &ReturnWords) -> SyscallReturn {
    let Some(decoded) = decode_return(words) else {
        return SyscallReturn::Done;
    };
    decoded
}

#[cfg(target_os = "none")]
impl Sys for SvcSys {
    fn syscall(&self, call: Syscall, outbox: &[u8], inbox: &mut [u8]) -> SyscallReturn {
        let words = encode_call(call, span_of(outbox), span_of_mut(inbox));
        result_of(&system_call(words))
    }

    fn log(&self, _label: &'static str, _value: i64) {}
}

/// Executes the system call instruction with the call words, and gives the result words.
#[cfg(all(target_os = "none", target_arch = "arm"))]
pub fn system_call(words: CallWords) -> ReturnWords {
    let mut result: ReturnWords = [0; 8];
    // SAFETY: `supervisor_call` reads eight words from its first argument and writes eight words
    // to its second argument; both point to arrays of eight `u32` that live for the whole call.
    #[allow(unsafe_code)]
    unsafe {
        supervisor_call(&raw const words, &raw mut result);
    }
    result
}

/// Loads the call words into r4 to r11, executes the supervisor call, and stores r4 to r11 into
/// the result words (SPH-ARCH-V7M-002). The function saves and restores r4 to r11, which the calling
/// convention gives to the callee, and uses no other stack.
///
/// # Safety
///
/// `words` and `result` shall point to arrays of eight `u32` that are valid for the call.
#[cfg(all(target_os = "none", target_arch = "arm"))]
// SAFETY: the body is the complete function in assembly: it follows the C calling convention,
// takes its arguments in r0 and r1, restores each callee-saved register and returns with `bx lr`.
#[unsafe(naked)]
#[allow(unsafe_code)]
// SAFETY: the function dereferences its two pointer arguments; the caller gives pointers to two
// arrays of eight words, as the safety section states.
unsafe extern "C" fn supervisor_call(words: *const CallWords, result: *mut ReturnWords) {
    core::arch::naked_asm!(
        "push {{r4-r11}}",
        "ldm r0, {{r4-r11}}",
        "svc #0",
        "stm r1, {{r4-r11}}",
        "pop {{r4-r11}}",
        "bx lr",
    )
}

/// Executes `ecall` with the call words in a0 to a7, and gives a0 to a7 as the result words
/// (SPH-ARCH-RV32-002).
#[cfg(all(target_os = "none", target_arch = "riscv32"))]
pub fn system_call(words: CallWords) -> ReturnWords {
    let [w0, w1, w2, w3, w4, w5, w6, w7] = words;
    let (r0, r1, r2, r3, r4, r5, r6, r7): (u32, u32, u32, u32, u32, u32, u32, u32);
    // SAFETY: `ecall` traps to the kernel, which reads a0 to a7 of the saved context and writes the
    // result words into them (SPH-ARCH-RV32-002); the instruction reads and writes no memory of the
    // task, and the kernel resumes the task at the next instruction.
    #[allow(unsafe_code)]
    unsafe {
        core::arch::asm!(
            "ecall",
            inlateout("a0") w0 => r0,
            inlateout("a1") w1 => r1,
            inlateout("a2") w2 => r2,
            inlateout("a3") w3 => r3,
            inlateout("a4") w4 => r4,
            inlateout("a5") w5 => r5,
            inlateout("a6") w6 => r6,
            inlateout("a7") w7 => r7,
            options(nostack),
        );
    }
    [r0, r1, r2, r3, r4, r5, r6, r7]
}

#[cfg(test)]
mod tests;
