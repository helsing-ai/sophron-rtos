// @relation(SPH-CHIP-H7-043, SPH-CHIP-H7-044, SPH-PORT-087, SPH-PORT-114, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The memory error reports of the STM32H7: the RAMECC monitors of each RAM (RM0433, chapter 3;
//! SPH-CHIP-H7-043) and the ECC of each flash bank (RM0433, section 4.7.7; SPH-CHIP-H7-044). The
//! register values and the decisions are here, so that a host test checks them; the register access
//! is in the target build.
//!
//! The chip layer enables the reports after the start-up RAM test, which writes each word of the
//! DTCM and the AXI SRAM and so gives each word a valid ECC code (SPH-PORT-085). An uncorrectable
//! error of a RAM or of the flash commands the safe state. A corrected error is counted, and the
//! self-test step of the corrected errors reads the count.

/// The base of RAMECC1 (D1), RAMECC2 (D2) and RAMECC3 (D3), with the number of monitors of each
/// unit (RM0433, table 8 and table 11).
pub const RAMECC_UNITS: [(usize, u8); 3] = [(0x5200_9000, 5), (0x4802_3000, 5), (0x5802_7000, 2)];

/// RAMECC_IER: GIE (bit 0), GECCDEIE (bit 2) and GECCDEBWIE (bit 3), the global interrupt of a
/// double error on a read and on a byte write (RM0433, section 3.4.1). GECCSEIE stays clear: a
/// single error gives no interrupt, and the self-test step reads its flag.
pub const RAMECC_IER_VALUE: u32 = 1 | (1 << 2) | (1 << 3);

/// RAMECC_MxCR: ECCDEIE (bit 3), ECCDEBWIE (bit 4) and ECCELEN (bit 5), the interrupt of a double
/// error on a read and on a byte write of the monitor, and the latch of the failing address (RM0433,
/// section 3.4.2). ECCSEIE stays clear.
pub const RAMECC_MCR_VALUE: u32 = (1 << 3) | (1 << 4) | (1 << 5);

/// RAMECC_MxSR.SEDCF (bit 0): a single error, detected and corrected (RM0433, section 3.4.3).
pub const RAMECC_SEDCF: u32 = 1;
/// RAMECC_MxSR.DEDF (bit 1) and DEBWDF (bit 2): a double error on a read and on a byte write.
pub const RAMECC_DOUBLE: u32 = (1 << 1) | (1 << 2);

/// Gives the offset of RAMECC_MxCR of monitor `monitor`, 1 to 5, in its unit: 0x20 times the
/// monitor (RM0433, section 3.4.2). Gives `None` for monitor 0 and above 5.
pub const fn monitor_cr_offset(monitor: u8) -> Option<usize> {
    if monitor == 0 || monitor > 5 {
        return None;
    }
    let mut offset: usize = 0;
    let mut count: u8 = 0;
    // HA-ALLOW(HA-BOUNDED-LOOP): at most five passes, one for each monitor below `monitor`.
    while count < monitor {
        offset = offset.saturating_add(0x20);
        count = count.saturating_add(1);
    }
    Some(offset)
}

/// Gives the offset of RAMECC_MxSR of monitor `monitor`: 0x24 plus 0x20 times the monitor minus one
/// (RM0433, section 3.4.3).
pub const fn monitor_sr_offset(monitor: u8) -> Option<usize> {
    let Some(cr) = monitor_cr_offset(monitor) else {
        return None;
    };
    Some(cr.saturating_add(4))
}

/// The value that clears the flags `flags` of RAMECC_MxSR and keeps the others: a flag is cleared by
/// a write of zero and kept by a write of one (rc_w0), and the reserved bits 31:3 stay at their reset
/// value of zero (RM0433, section 3.4.3).
pub const fn ramecc_clear(flags: u32) -> u32 {
    (RAMECC_SEDCF | RAMECC_DOUBLE) & !flags
}

/// The offset of the register block of flash bank 2 from that of bank 1 (RM0433, table 20).
pub const FLASH_BANK2: usize = 0x100;
/// FLASH_KEYR1, FLASH_CR1, FLASH_SR1 and FLASH_CCR1 in the flash interface (RM0433, table 20).
pub const FLASH_KEYR: usize = 0x04;
/// FLASH_CR1.
pub const FLASH_CR: usize = 0x0C;
/// FLASH_SR1.
pub const FLASH_SR: usize = 0x10;
/// FLASH_CCR1.
pub const FLASH_CCR: usize = 0x14;
/// The unlock keys of FLASH_CR1 and FLASH_CR2, in this order (RM0433, section 4.5.1).
pub const FLASH_KEYS: [u32; 2] = [0x4567_0123, 0xCDEF_89AB];
/// FLASH_CRx.LOCK (bit 0).
pub const FLASH_LOCK: u32 = 1;
/// FLASH_CRx.SNECCERRIE (bit 25) and DBECCERRIE (bit 26) (RM0433, section 4.9.4).
pub const FLASH_ECC_IE: u32 = (1 << 25) | (1 << 26);
/// FLASH_SRx.SNECCERR (bit 25), and FLASH_CCRx.CLR_SNECCERR at the same bit.
pub const FLASH_SNECCERR: u32 = 1 << 25;
/// FLASH_SRx.DBECCERR (bit 26), and FLASH_CCRx.CLR_DBECCERR at the same bit.
pub const FLASH_DBECCERR: u32 = 1 << 26;

/// The interrupt of the flash interface, `flash_it`, and of the RAMECC units: RM0433 table 147 gives
/// RAMECC1, RAMECC2 and RAMECC3 one position. The table names the signal of RAMECC3 `ramecc2_it`,
/// in the row of position 152, so the name of the signal is a typing error and the position holds.
pub const FLASH_IRQ: u8 = 11;
/// The interrupt of RAMECC1, RAMECC2 and RAMECC3.
pub const RAMECC_IRQ: u8 = 152;

/// The fault interrupts of the chip layer: the flash interface and the RAMECC units
/// (SPH-SHIM-063).
pub const FAULT_IRQS: [u8; 2] = [FLASH_IRQ, RAMECC_IRQ];

/// The source of a fault interrupt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultSource {
    /// The ECC of a flash bank.
    Flash,
    /// A RAMECC monitor.
    Ramecc,
    /// An interrupt that is not a fault interrupt of the chip layer.
    Other,
}

/// Gives the source of interrupt `irq`.
pub const fn fault_source(irq: u8) -> FaultSource {
    if irq == FLASH_IRQ {
        return FaultSource::Flash;
    }
    if irq == RAMECC_IRQ {
        return FaultSource::Ramecc;
    }
    FaultSource::Other
}

/// Gives the value of FLASH_CRx with the ECC interrupts on: SNECCERRIE and DBECCERRIE set, each other
/// bit kept (SPH-CHIP-H7-044).
pub const fn with_flash_ecc_interrupts(cr: u32) -> u32 {
    cr | FLASH_ECC_IE
}

/// Tells whether RAMECC_MxCR of a monitor holds the value that the chip layer wrote (SPH-PORT-114).
/// The chip layer writes the whole register, and its reserved bits read zero (RM0433, section
/// 3.4.2), so each bit counts.
pub const fn ramecc_monitor_holds(cr: u32) -> bool {
    cr == RAMECC_MCR_VALUE
}

/// Tells whether RAMECC_IER of a unit holds the value that the chip layer wrote (SPH-PORT-114).
pub const fn ramecc_unit_holds(ier: u32) -> bool {
    ier == RAMECC_IER_VALUE
}

/// Tells whether FLASH_CRx holds SNECCERRIE and DBECCERRIE (SPH-PORT-114). The chip layer keeps each
/// other bit of the register, and sets LOCK again, so only these two bits count.
pub const fn flash_ecc_holds(cr: u32) -> bool {
    cr & FLASH_ECC_IE == FLASH_ECC_IE
}

/// Tells whether a self-test step of the corrected errors passes: no corrected error since its last
/// call (SPH-PORT-087).
pub const fn no_corrected_error(count: u32) -> bool {
    count == 0
}

/// What one read of the status of the memory errors found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ErrorReport {
    /// True when a RAM or a flash bank holds an uncorrectable error.
    pub uncorrectable: bool,
    /// The number of corrected errors that the read found.
    pub corrected: u32,
}

impl ErrorReport {
    /// Adds the report of one more status register.
    pub const fn with(self, other: ErrorReport) -> ErrorReport {
        ErrorReport {
            uncorrectable: self.uncorrectable || other.uncorrectable,
            corrected: self.corrected.saturating_add(other.corrected),
        }
    }
}

/// Gives the report of a value of RAMECC_MxSR: a double error is uncorrectable, and SEDCF is one
/// corrected error. The flag holds no count, so each read of a set flag counts one.
pub const fn ramecc_report(status: u32) -> ErrorReport {
    ErrorReport {
        uncorrectable: status & RAMECC_DOUBLE != 0,
        corrected: if status & RAMECC_SEDCF != 0 { 1 } else { 0 },
    }
}

/// Gives the report of a value of FLASH_SRx: DBECCERR is uncorrectable, and SNECCERR is one
/// corrected error.
pub const fn flash_report(status: u32) -> ErrorReport {
    ErrorReport {
        uncorrectable: status & FLASH_DBECCERR != 0,
        corrected: if status & FLASH_SNECCERR != 0 { 1 } else { 0 },
    }
}

#[cfg(test)]
mod tests;
