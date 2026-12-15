// @relation(SPH-ARCH-RV32-001, SPH-ARCH-RV32-005, SPH-ARCH-RV32-006, SPH-SHIM-029, SPH-SHIM-030, SPH-SHIM-034, SPH-SHIM-035, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron architecture layer for an RV32IMAC hart with machine mode and user mode, and no
//! floating-point unit (SPH-ARCH-RV32-001). The kernel runs in machine mode and each task in user
//! mode.
//!
//! The layer serves only a hart without a data cache, because the physical memory protection unit
//! has no cache attribute: each shared region is then coherent (SPH-ARCH-RV32-006). The Hazard3 core
//! of the RP2350 holds no cache.
//!
//! The pure parts are here as functions that the host tests and the proofs reach: the encoding of a
//! region record into a NAPOT region of the physical memory protection unit (SPH-ARCH-RV32-005), the
//! trap of each cause (SPH-ARCH-RV32-004), and the saved context of a task (SPH-ARCH-RV32-003). The
//! CSR access and the trap entry are in the target build only, in the declared `unsafe_budget`
//! (HA-UNSAFE-BUDGET).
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

#[cfg(all(target_os = "none", not(target_arch = "riscv32")))]
compile_error!("the RV32 layer builds for riscv32imac-unknown-none-elf only");

mod frame;
mod pmp;
mod selftest;
#[cfg(target_os = "none")]
#[allow(
    unsafe_code,
    reason = "the CSR access and the trap entry of the target"
)]
mod target;
mod trap;

pub use frame::{
    A0, CALL_WORDS, FAULTING_RETURN, GPR_WORDS, MEPC_OFFSET, MSTATUS_OFFSET, RA, SP, SavedContext,
};
pub use pmp::{
    BitOrder, COVERS, DYNAMIC_REGIONS, DYNAMIC_REGIONS_USIZE, GRANULE, HARDWIRED_WINDOWS, OFF,
    PmpRead, PmpRegion, TASK_REGIONS, accepts_napot, covers, decode_napot, encode_region,
    holds_regions,
};
pub use selftest::{READ_BACK_BOUND_US, SELF_TEST_STEPS};
#[cfg(target_os = "none")]
pub use target::{
    Rv32, Rv32Processor, TrapCell, VECTORS, Vectors, claim, configure, disable_interrupts, start,
    take, trap_of,
};
pub use trap::{
    CAUSE_ECALL_USER, CAUSE_EXTERNAL, MCAUSE_INTERRUPT, MSTATUS_MIE, MSTATUS_MPIE, MSTATUS_MPP,
    Mode, exception_trap, fault_kind, interrupt_trap, mode_of, return_to_task,
};

#[cfg(kani)]
mod proofs;
