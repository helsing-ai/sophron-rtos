// @relation(SPH-BLD-007, SPH-KRN-003, SPH-BLD-049, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron image table: a fixed little-endian byte layout.
//!
//! The build tool encodes the table with [`encode`]. The kernel and the architecture shim read
//! it with [`Table::parse`].
//!
//! | Part | Size | Content |
//! | --- | --- | --- |
//! | Header | 20 | magic `u32`, version `u16`, task count `u8`, interrupt count `u8`, region count `u8`, region limit `u8`, MPU flags `u8`, supervisor `u8`, fault bits `u32`, flags `u8`, core index `u8`, task capacity `u8`, interrupt capacity `u8` |
//! | Task | 44 + 2 × M each | name `[u8; 16]`, band `u8`, priority `u8`, first region `u8`, region count `u8`, restart limit `u8`, restart window s `u24`, budget µs `u32`, stack bytes `u32`, send mask, post mask, period µs `u32`, period budget µs `u32`, grants `u8` (bit 0 fault report, bit 1 task state, bit 2 self-test), 3 reserved |
//! | Interrupt | 8 each | number `u8`, owner `u8`, 2 reserved, bits `u32` |
//! | Region | 12 each | base `u32`, size `u32`, attributes `u32` |
//! | Kernel image | 12 | start address `u32`, length `u32`, CRC-32C `u32` |
//! | Task image | 8 each | length `u32`, CRC-32C `u32`, in task order |
//! | Table CRC | 4 | CRC-32C `u32` of each byte before it |
//!
//! M is the number of bytes of a task mask: 4, 8 or 16 for a task capacity of 32, 64 or 128
//! (SPH-KRN-087, SPH-BLD-054). Each mask is little-endian.
//!
//! [`encode`] writes the image part as zero. After the link, the build tool fills it with [`seal`]
//! (SPH-BLD-049), and the shim core checks it at boot (SPH-SHIM-058).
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

mod crc;
mod dma;
mod layout;
mod read;
mod write;

pub use crc::{
    CRC32C_INIT, CRC32C_POLY_REFLECTED, bitwise_step, crc32c, crc32c_byte, crc32c_finish,
    crc32c_update,
};

pub use dma::{
    DMA_ENTRY_LEN, DMA_HEADER_LEN, DMA_MAGIC, DMA_MASTER_LEN, DMA_VERSION, DmaEncodeError,
    DmaEntry, dma_count, dma_entry, dma_len, encode_dma,
};
pub use layout::{
    BAND_OFFSET, BUDGET_OFFSET, Band, CORE_OFFSET, FAULT_BITS_OFFSET, FIRST_REGION_OFFSET,
    FLAG_DEBUG_IMAGE, FLAGS_OFFSET, FLAGS_WORD_KNOWN, GRANT_FAULT_REPORT, GRANT_SELF_TEST,
    GRANT_TASK_STATE, GRANTS_OFFSET, HEADER_LEN, INTERRUPT_CAPACITY_OFFSET, IRQ_BITS_OFFSET,
    IRQ_COUNT_OFFSET, IRQ_LEN, IRQ_NUMBER_OFFSET, IRQ_OWNER_OFFSET, IrqEntry, KERNEL_CRC_OFFSET,
    KERNEL_IMAGE_LEN, KERNEL_LENGTH_OFFSET, KERNEL_START_OFFSET, KernelImage, MAGIC, MAGIC_OFFSET,
    MAX_RESTART_WINDOW_S, MPU_BACKGROUND_DISABLED, MPU_FLAGS_OFFSET, MPU_NAPOT, MPU_PMSAV8,
    NAME_LEN, NAME_OFFSET, PERIOD_BUDGET_OFFSET, PERIOD_OFFSET, POST_MASK_OFFSET, PRIORITY_OFFSET,
    REGION_ATTRIBUTES_OFFSET, REGION_BASE_OFFSET, REGION_COUNT_OFFSET, REGION_DEVICE,
    REGION_EXECUTE, REGION_LEN, REGION_LIMIT_OFFSET, REGION_READ, REGION_SECRET, REGION_SHARED,
    REGION_SIZE_OFFSET, REGION_WRITE, RESTART_OFFSET, RegionEntry, SEND_MASK_OFFSET, STACK_OFFSET,
    SUPERVISOR_OFFSET, TABLE_CRC_LEN, TASK_CAPACITY_OFFSET, TASK_COUNT_OFFSET,
    TASK_IMAGE_CRC_OFFSET, TASK_IMAGE_LEN, TASK_IMAGE_LENGTH_OFFSET, TASK_LEN,
    TASK_REGION_COUNT_OFFSET, TableHeader, TaskEntry, TaskImage, VERSION, VERSION_OFFSET,
    records_len, table_len,
};
pub use read::{ParseError, Table};
pub use write::{EncodeError, SealError, encode, seal};

#[cfg(kani)]
mod proofs;
