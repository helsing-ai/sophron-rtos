// @relation(SPH-PORT-085, SPH-PORT-086, SPH-CHIP-S32K3-003, SPH-CHIP-S32K3-023, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The RAM that the chip layer declares for the start-up test (SPH-PORT-085): the DTCM of CM7_0 and
//! the SRAM, which hold the kernel data, the reset stack and the task data. The DTCM takes 32-bit
//! words, and the SRAM 64-bit words, because a narrower write to the SRAM is a read-modify-write of
//! its ECC word (S32K3 reference manual, sections 20.6 and 20.7). The first element of March C-
//! writes each double word of the SRAM before any read, so it also initialises its ECC
//! (SPH-CHIP-S32K3-003). The memory preparation wrote the DTCM before the test (SPH-CHIP-S32K3-023).

use crate::memory::{DTCM_END, DTCM_START};
use crate::reset::{SRAM_END, SRAM_START};
use hs_sophron_shim_core::Ram;

/// The DTCM of CM7_0.
pub const DTCM: Ram = Ram {
    base: DTCM_START,
    size: DTCM_END - DTCM_START,
};

/// The SRAM.
pub const SRAM: Ram = Ram {
    base: SRAM_START,
    size: SRAM_END - SRAM_START,
};

/// The RAMs of 32-bit words that the start-up test covers.
pub const TESTED_WORDS: [Ram; 1] = [DTCM];
/// The RAMs of 64-bit words that the start-up test covers.
pub const TESTED_DOUBLES: [Ram; 1] = [SRAM];
