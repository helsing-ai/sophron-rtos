// @relation(SPH-CHIP-S32K3-023, SPH-CHIP-S32K3-030, SPH-PORT-095, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The memory preparation of the S32K358: the DTCM and the ITCM of CM7_0, which no reset initialises
//! (SPH-CHIP-S32K3-023, SPH-CHIP-S32K3-030). The bounds are here, so that a host test holds them
//! against the board declaration; the loop that writes them is in the target build. The ITCM loop
//! writes each doubleword with a store of two registers, the only width that initialises its ECC code
//! (S32K3 reference manual, section 3.5 and Table 101); `check-reset-entry.sh` checks that store in
//! the linked image.

/// The base of the DTCM of CM7_0.
pub const DTCM_START: u32 = 0x2000_0000;
/// The end of the DTCM: 128 KiB above [`DTCM_START`].
pub const DTCM_END: u32 = 0x2002_0000;
/// The width in bytes of each write of the memory preparation: one word, the width that
/// initialises the ECC code of a DTCM word with no read (S32K3 reference manual, section 20.6).
pub const DTCM_WRITE_BYTES: u32 = 4;

/// The base of the ITCM of CM7_0, at its local address.
pub const ITCM_START: u32 = 0x0000_0000;
/// The end of the ITCM: 64 KiB above [`ITCM_START`], the ITCM of CM7_0 and of its checker core in
/// lockstep (S32K3 reference manual, Table 100).
pub const ITCM_END: u32 = 0x0001_0000;
