// @relation(DEMO-NUCLEO-H7-007, BOARD-NUCLEO-H7-009, BOARD-NUCLEO-H7-010, BOARD-NUCLEO-H7-011, SPH-CHIP-H7-030, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `net` of the NUCLEO-H753ZI demonstration. The task image is the shared source `demos/net/task.rs`;
//! this file gives it the bus clock of the MAC and the PHY parts of the board.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![allow(missing_docs, reason = "Baseline profile demonstration task")]

/// The bus clock of the MAC, from which the driver computes the MDC divider.
#[cfg(target_os = "none")]
const BUS_HZ: u32 = hs_sophron_chip_stm32h7x3::AHB_HZ;

/// The PHY parts that the board carries.
#[cfg(target_os = "none")]
const PHY_PARTS: &[hs_sophron_device_cores::phy::Identity] =
    &[hs_sophron_device_cores::phy::LAN8742A];

/// The image; it exists for the target only.
#[cfg(target_os = "none")]
mod image {
    include!("../../net/task.rs");
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
