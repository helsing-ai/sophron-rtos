// @relation(SPH-ARCH-V8M-016, SPH-ARCH-V8M-017, SPH-ARCH-V8M-004, SPH-SHIM-032, SPH-ARCH-ARM-001, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the floating-point state of the hard-float variant (SPH-ARCH-V8M-016, SPH-ARCH-V8M-017):
//! the layout of the saved context that the trap entry fills, and the FPCCR value, against the
//! FPCCR layout of the ARMv8-M Architecture Reference Manual (D1.2.97): ASPEN bit 31, LSPEN bit 30,
//! TS bit 26.
#![allow(missing_docs, reason = "test code")]

use core::mem::{offset_of, size_of};
use hs_sophron_arch_armv8m::{
    EXC_RETURN_NO_FP, EXC_RETURN_THREAD_PSP, FPCCR_VALUE, HardFloatContext, SoftFloatContext,
};

/// The trap entry stores r4 to r11, then PSP, CONTROL, PSPLIM and EXC_RETURN, then s16 to s31 with
/// a store-multiple from the end of EXC_RETURN, so s16 to s31 follow EXC_RETURN directly.
/// @relation(SPH-ARCH-V8M-016, SPH-SHIM-032, scope=function, role=Verifies)
#[test]
fn the_hard_float_context_holds_s16_to_s31_after_exc_return() {
    assert_eq!(offset_of!(HardFloatContext, exc_return), 4 * 11);
    assert_eq!(offset_of!(HardFloatContext, s16_s31), 4 * 12);
    assert_eq!(size_of::<HardFloatContext>(), 4 * (12 + 16));
}

/// The soft-float context holds no floating-point register, so its layout does not change with the
/// hard-float variant (SPH-ARCH-V8M-004).
/// @relation(SPH-ARCH-V8M-004, SPH-ARCH-ARM-001, scope=function, role=Verifies)
#[test]
fn the_soft_float_context_holds_no_floating_point_register() {
    assert_eq!(offset_of!(SoftFloatContext, exc_return), 4 * 11);
    assert_eq!(size_of::<SoftFloatContext>(), 4 * 12);
}

/// The first context of a task resumes with no floating-point frame, so the trap entry writes zero
/// to s0 to s31 and FPSCR before the task runs (SPH-ARCH-V8M-016).
/// @relation(SPH-ARCH-V8M-016, scope=function, role=Verifies)
#[test]
fn a_first_context_has_no_floating_point_frame() {
    let context = HardFloatContext::first(0x3001_0000, 0x3001_0400);
    assert_eq!(EXC_RETURN_NO_FP, 1 << 4, "EXC_RETURN.FType");
    assert_eq!(context.exc_return, EXC_RETURN_THREAD_PSP);
    assert_ne!(context.exc_return & EXC_RETURN_NO_FP, 0);
    assert_eq!(context.s16_s31, [0; 16]);
}

/// ASPEN set, LSPEN and TS clear: the processor stacks s0 to s15 at each entry, with no lazy
/// stacking, and does not push s16 to s31 onto the task stack (SPH-ARCH-V8M-017).
/// @relation(SPH-ARCH-V8M-017, scope=function, role=Verifies)
#[test]
fn the_floating_point_state_is_stacked_at_once_and_not_extended() {
    assert_eq!(FPCCR_VALUE & (1 << 31), 1 << 31, "ASPEN set");
    assert_eq!(FPCCR_VALUE & (1 << 30), 0, "LSPEN clear");
    assert_eq!(FPCCR_VALUE & (1 << 26), 0, "TS clear");
    assert_eq!(FPCCR_VALUE, 1 << 31, "no other bit");
}
