// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The kernel image of the QEMU demonstration system for board `qemu-an500`, the QEMU machine
//! mps2-an500 (SPH-PORT-024).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![allow(missing_docs, reason = "Baseline profile kernel image")]

#[cfg(target_os = "none")]
use hs_sophron_chip_qemu_mps2 as chip;

// The controlled pins and the safe-state stops of the board: the build stops when the board
// declares one, which the emulated machine does not have (SPH-BLD-031).
#[cfg(target_os = "none")]
mod board {
    use super::chip;
    include!(concat!(env!("OUT_DIR"), "/board_qemu-an500.rs"));
    const _: (&[chip::ControlledPin], &[chip::Stop]) =
        (SOPHRON_CONTROLLED_PINS, SOPHRON_SAFE_STATE_STOPS);
}

include!("kernel_common.rs");
