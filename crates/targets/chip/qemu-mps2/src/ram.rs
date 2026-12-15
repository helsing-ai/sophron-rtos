// @relation(SPH-PORT-085, SPH-PORT-086, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The RAM that the chip layer declares for the start-up test (SPH-PORT-085). The test covers the
//! RAM of the board that holds the kernel data and the task data: SSRAM2 and SSRAM3, at
//! 0x2000_0000 (QEMU `hw/arm/mps2.c`, AN386 and AN500). SSRAM1 at address zero holds the code of the
//! images, which the emulator loads before the reset, so it is not tested. Each word is 32 bits.

use hs_sophron_shim_core::Ram;

/// The SSRAM2 and SSRAM3 of the machine, as the board declares them.
pub const SSRAM23: Ram = Ram {
    base: 0x2000_0000,
    size: 0x0040_0000,
};

/// The RAMs that the start-up test covers.
pub const TESTED_RAM: [Ram; 1] = [SSRAM23];
