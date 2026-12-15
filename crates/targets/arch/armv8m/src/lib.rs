// @relation(SPH-ARCH-V8M-001, SPH-ARCH-V8M-006, SPH-ARCH-ARM-001, SPH-SHIM-034, SPH-SHIM-029, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron architecture layer for ARMv8-M Mainline, in Secure state only (SPH-ARCH-V8M-001).
//!
//! The crate holds both variants (SPH-ARCH-ARM-001): `armv8m`, soft float, for a core with no
//! floating-point unit, and `armv8m-hf`, hard float. The floating-point ABI of the target selects the
//! variant: `thumbv8m.main-none-eabi` builds `armv8m`, and `thumbv8m.main-none-eabihf` builds
//! `armv8m-hf`. The two differ in the saved context, the coprocessor access, FPCCR and the trap
//! entry. The host tests reach the values of both variants.
//!
//! The pure parts are here as functions that the host tests and the proofs reach: the encoding of
//! a region record into the PMSAv8 registers and the check of the region rules (SPH-ARCH-V8M-006), the
//! classification of a fault (SPH-ARCH-V8M-005), the exception frames, and the trap of each exception
//! number (SPH-ARCH-V8M-011). The
//! register access and the exception entries are in the target build only, in the declared
//! `unsafe_budget` (HA-UNSAFE-BUDGET).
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
    clippy::string_slice
)]

mod access;
mod fault;
mod frame;
mod mpu;
#[cfg(target_os = "none")]
mod registers;
mod selftest;
#[cfg(target_os = "none")]
#[allow(
    unsafe_code,
    reason = "the register access and the exception entries of the target"
)]
mod target;
mod trap;

pub use access::{
    CCR_USERSETMPEND, CPACR_HARD_FLOAT, CPACR_SOFT_FLOAT, CPACR_VALUE, EARLIER_STATE, EarlierState,
    FPCCR_VALUE, ICSR_PENDSTCLR, ICSR_PENDSVCLR, ID_PFR1_SECURITY, ITNS_VALUE, NSACR_VALUE,
    NVIC_WORDS, NvicWrite, SCR_VALUE, SHCSR_BUSFAULTPENDED, SHCSR_MEMFAULTPENDED,
    SHCSR_SVCALLPENDED, SHCSR_USGFAULTPENDED, ccr_value, clear_pending_write, demcr_value,
    has_security_extension,
};
pub use fault::{FaultStatus, Origin, classify};
pub use frame::{
    BASIC_FRAME_WORDS, CONTROL_UNPRIVILEGED, EXC_RETURN_NO_FP, EXC_RETURN_THREAD_PSP,
    FAULTING_RETURN, FIRST_FRAME_BYTES, HardFloatContext, SavedContext, SoftFloatContext,
    XPSR_THUMB, first_frame, origin_of,
};
pub use mpu::{
    ATTR_CODE_WRITE_THROUGH, ATTR_DEVICE, ATTR_NORMAL, CachePolicy, MAIR0, MpuRegion,
    accepts_pmsav8, encode_region, encode_region_with, holds_region, holds_region_with,
};
pub use selftest::{READ_BACK_BOUND_US, SELF_TEST_STEPS};
#[cfg(target_os = "none")]
pub use target::{
    ArmV8m, ArmV8mProcessor, TrapCell, VECTORS, Vectors, configure, disable_interrupts, start,
    take, take_with, trap_of,
};
pub use trap::{
    CFSR_IMPRECISERR, DFSR_BKPT, DFSR_EVENTS, EXCEPTION_BUSFAULT, EXCEPTION_DEBUGMONITOR,
    EXCEPTION_IRQ0, EXCEPTION_MEMMANAGE, EXCEPTION_NMI, EXCEPTION_SVCALL, EXCEPTION_USAGEFAULT,
    EntryStatus, is_fault, repend_after, trap_for,
};

#[cfg(kani)]
mod proofs;
