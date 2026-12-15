// @relation(SPH-PORT-003, SPH-PORT-004, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron task interface: the system-call types, the [`Sys`] trait and the [`Timer`] handle.
//!
//! Task code reaches the kernel only through [`Sys`] (SPH-PORT-003), and receives its
//! implementation as a parameter of its entry function (SPH-PORT-004), which it gives through the
//! trait [`Task`] (SPH-PORT-093). Each port implements
//! [`Sys::syscall`] and [`Sys::log`]; the other methods are defined here once, for every port.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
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
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects
    )
)]

mod abi;
mod capacity;
mod deadlines;
mod entry;
mod senders;
mod start;
mod sys;
mod timer;
mod wiring;
mod words;

#[cfg(hax)]
#[cfg(not(any(sophron_tasks = "64", sophron_tasks = "128")))]
pub use abi::task_has_bit;
pub use abi::{
    DeviceId, FAULT_PART_TASKS, FaultKind, FaultPart, FaultRecord, MAX_DEVICE_ID_BITS, MAX_PAYLOAD,
    Request, StepResult, Syscall, SyscallReturn, TaskId, TaskIndex, TaskStatus,
};
#[cfg(hax)]
#[cfg(not(any(sophron_interrupts = "64", sophron_interrupts = "128")))]
pub use capacity::irq_has_bit;
pub use capacity::{
    FAULT_PARTS, INTERRUPT_CAPACITY, IrqMask, MAX_INTERRUPTS, MAX_TASKS, TASK_CAPACITY,
    TASK_MASK_BYTES, TaskMask, irq_bit,
};
pub use deadlines::Deadlines;
pub use entry::Task;
pub use senders::DestructiveTestSenders;
pub use start::Start;
pub use sys::{Incoming, Payload, Received, ReplyOutcome, SendOutcome, Sys};
pub use timer::{Timer, microseconds_of};
pub use wiring::{
    BlockBufferGrant, BlockClient, DmaGrant, I2cDeviceHandle, OutputPinHandle, OutputType,
    PinGrant, SharedMemory, SpiDeviceHandle,
};
pub use words::{
    CallWords, DecodedCall, ReturnWords, Span, decode_call, decode_return, encode_call,
    encode_return,
};
