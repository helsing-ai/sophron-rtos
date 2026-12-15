// @relation(SPH-PORT-085, SPH-PORT-086, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The RAM that the chip layer declares for the start-up test (SPH-PORT-085): the SRAM of the
//! SSE-200 subsystem at its Secure alias 0x3000_0000, which holds the kernel data and the task data,
//! as the board declares it. The block RAM at 0x1000_0000 holds the code of the images, which the
//! emulator loads before the reset, so it is not tested. Each word is 32 bits.

use hs_sophron_shim_core::Ram;

/// The SRAM of the machine, Secure alias, as the board declares it.
pub const SRAM: Ram = Ram {
    base: 0x3000_0000,
    size: 0x0002_0000,
};

/// The RAMs that the start-up test covers.
pub const TESTED_RAM: [Ram; 1] = [SRAM];
