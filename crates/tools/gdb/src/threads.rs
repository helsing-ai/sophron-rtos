// @relation(SPH-DBG-041, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The registers of a task that does not run, from its saved context and its exception frame
//! (SPH-DBG-041).
//!
//! The hardware stacks r0 to r3, r12, lr, pc and xPSR at the process stack pointer on the entry to
//! the trap. With floating-point state, s0 to s15 and FPSCR follow, and one reserved word. The trap
//! entry saves r4 to r11 and, with floating-point state, s16 to s31 in the saved context.

use crate::layout::SavedContext;

/// The size of the basic exception frame in bytes.
pub const BASIC_FRAME_BYTES: u32 = 32;
/// The size of the floating-point extension of the frame: s0 to s15, FPSCR and a reserved word.
pub const FP_EXTENSION_BYTES: u32 = 72;
/// Bit 9 of the stacked xPSR: the hardware added a padding word to align the stack.
const XPSR_PADDED: u32 = 1 << 9;

/// The floating-point registers of a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FpuRegisters {
    /// s0 to s31.
    pub s: [u32; 32],
    /// FPSCR.
    pub fpscr: u32,
}

/// The registers of one task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Registers {
    /// r0 to r12, sp, lr and pc.
    pub core: [u32; 16],
    /// xPSR.
    pub xpsr: u32,
    /// The floating-point registers, when the frame of the task holds them.
    pub fpu: Option<FpuRegisters>,
}

/// Builds the registers of a task from its saved context, the eight words of its basic frame and,
/// with floating-point state, the eighteen words of the frame extension.
pub fn task_registers(context: &SavedContext, frame: &[u32; 8], extension: &[u32]) -> Registers {
    let [r0, r1, r2, r3, r12, lr, pc, xpsr] = *frame;
    let [r4, r5, r6, r7, r8, r9, r10, r11] = context.r4_r11;
    let frame_bytes = if context.has_fp_frame() {
        BASIC_FRAME_BYTES + FP_EXTENSION_BYTES
    } else {
        BASIC_FRAME_BYTES
    };
    let padding = if xpsr & XPSR_PADDED == 0 { 0 } else { 4 };
    let sp = context.psp.wrapping_add(frame_bytes).wrapping_add(padding);
    let fpu = fp_registers(context, extension);
    Registers {
        core: [
            r0, r1, r2, r3, r4, r5, r6, r7, r8, r9, r10, r11, r12, sp, lr, pc,
        ],
        xpsr: xpsr & !XPSR_PADDED,
        fpu,
    }
}

fn fp_registers(context: &SavedContext, extension: &[u32]) -> Option<FpuRegisters> {
    if !context.has_fp_frame() {
        return None;
    }
    let low = extension.get(..16)?;
    let fpscr = *extension.get(16)?;
    let mut s = [0u32; 32];
    s[..16].copy_from_slice(low);
    s[16..].copy_from_slice(&context.s16_s31);
    Some(FpuRegisters { s, fpscr })
}
