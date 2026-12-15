// @relation(SPH-ARCH-V7M-004, SPH-ARCH-V7M-005, SPH-ARCH-ARM-001, SPH-SHIM-033, SPH-SHIM-034, SPH-SHIM-029, SPH-ARCH-V7M-015, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron architecture layer for ARMv7-M.
//!
//! The crate holds the hard-float variant, `armv7m-hf` (SPH-ARCH-ARM-001). The floating-point ABI of the
//! target selects the variant, so a target build for another ABI does not compile.
//!
//! The pure parts are here as functions that the host tests and the proofs reach: the encoding of
//! a region record into the registers of the memory protection unit (SPH-ARCH-V7M-005), and the
//! classification of a fault from the fault status registers (SPH-ARCH-V7M-004), the exception frames,
//! and the trap of each exception number (SPH-ARCH-V7M-010). The register access and the exception
//! entries are in the target build only, in the declared `unsafe_budget` (HA-UNSAFE-BUDGET).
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

#[cfg(all(target_os = "none", not(target_abi = "eabihf")))]
compile_error!(
    "the ARMv7-M layer holds the hard-float variant only: build for thumbv7em-none-eabihf"
);

mod access;
mod cache;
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
    CCR_USERSETMPEND, CPACR_VALUE, EARLIER_STATE, EarlierState, ICSR_PENDSTCLR, ICSR_PENDSVCLR,
    NVIC_WORDS, NvicWrite, SCR_VALUE, SHCSR_BUSFAULTPENDED, SHCSR_MEMFAULTPENDED,
    SHCSR_SVCALLPENDED, SHCSR_USGFAULTPENDED, bus_fault_status_set, ccr_value, clear_pending_write,
    demcr_value, injection_aligned,
};
pub use cache::{CCR_DC, CCR_IC, CacheEnables, CacheGeometry, caches_to_enable};
pub use fault::{FaultStatus, Origin, classify};
pub use frame::{
    BASIC_FRAME_WORDS, CONTROL_UNPRIVILEGED, EXC_RETURN_NO_FP, EXC_RETURN_THREAD_PSP,
    FAULTING_RETURN, FIRST_FRAME_BYTES, SavedContext, XPSR_THUMB, first_frame, origin_of,
};
pub use mpu::{
    CachePolicy, MpuRegion, accepts_pmsav7, encode_region, encode_region_with, holds_region,
};
pub use selftest::{READ_BACK_BOUND_US, SELF_TEST_STEPS};
#[cfg(target_os = "none")]
pub use target::{
    ArmV7m, ArmV7mProcessor, TrapCell, VECTORS, Vectors, configure, disable_interrupts, start,
    take, take_with, trap_of,
};
pub use trap::{
    CFSR_IMPRECISERR, DFSR_BKPT, DFSR_EVENTS, EXCEPTION_BUSFAULT, EXCEPTION_DEBUGMONITOR,
    EXCEPTION_IRQ0, EXCEPTION_MEMMANAGE, EXCEPTION_NMI, EXCEPTION_SVCALL, EXCEPTION_USAGEFAULT,
    EntryStatus, is_fault, repend_after, trap_for,
};

#[cfg(kani)]
mod proofs;
