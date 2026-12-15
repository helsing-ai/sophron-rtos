// @relation(SPH-CHIP-H7-043, SPH-CHIP-H7-044, SPH-PORT-087, SPH-PORT-114, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the register values and the decisions of the memory error reports.

use super::*;

/// The units, their monitors and the register offsets of RM0433, chapter 3.
/// @relation(SPH-CHIP-H7-043, scope=function, role=Verifies)
#[test]
fn each_ramecc_monitor_has_its_registers() {
    assert_eq!(
        RAMECC_UNITS,
        [(0x5200_9000, 5), (0x4802_3000, 5), (0x5802_7000, 2)]
    );
    assert_eq!(monitor_cr_offset(1), Some(0x20));
    assert_eq!(monitor_sr_offset(1), Some(0x24));
    assert_eq!(monitor_cr_offset(5), Some(0xA0));
    assert_eq!(monitor_sr_offset(5), Some(0xA4));
    assert_eq!(monitor_cr_offset(0), None, "monitor numbers start at 1");
    assert_eq!(
        monitor_cr_offset(6),
        None,
        "a unit has at most five monitors"
    );
    assert_eq!(monitor_sr_offset(6), None);
}

/// The double error of a read and of a byte write give an interrupt; a single error gives none.
/// @relation(SPH-CHIP-H7-043, scope=function, role=Verifies)
#[test]
fn only_a_double_error_of_a_ram_interrupts() {
    assert_eq!(RAMECC_IER_VALUE & 1, 1, "GIE");
    assert_eq!(RAMECC_IER_VALUE & (1 << 1), 0, "no GECCSEIE");
    assert_eq!(
        RAMECC_IER_VALUE & (0b11 << 2),
        0b11 << 2,
        "GECCDEIE, GECCDEBWIE"
    );
    assert_eq!(RAMECC_MCR_VALUE & (1 << 2), 0, "no ECCSEIE");
    assert_eq!(
        RAMECC_MCR_VALUE & (0b111 << 3),
        0b111 << 3,
        "ECCDEIE, ECCDEBWIE, ECCELEN"
    );
    assert_eq!(RAMECC_MCR_VALUE & !0b11_1000, 0, "no reserved bit");
}

/// @relation(SPH-CHIP-H7-043, SPH-PORT-087, scope=function, role=Verifies)
#[test]
fn a_double_error_of_a_ram_is_uncorrectable() {
    for status in [0b010, 0b100, 0b110, 0b111] {
        assert!(ramecc_report(status).uncorrectable, "{status:#b}");
    }
    for status in [0b000, 0b001] {
        assert!(!ramecc_report(status).uncorrectable, "{status:#b}");
    }
    assert_eq!(ramecc_report(0b001).corrected, 1);
    assert_eq!(ramecc_report(0b011).corrected, 1);
    assert_eq!(ramecc_report(0b000).corrected, 0);
    assert_eq!(ramecc_report(0b110).corrected, 0);
}

/// A write of zero clears a flag of RAMECC_MxSR, and a write of one keeps it.
/// @relation(SPH-CHIP-H7-043, scope=function, role=Verifies)
#[test]
fn the_clear_writes_zero_to_the_cleared_flags_only() {
    let value = ramecc_clear(RAMECC_SEDCF);
    assert_eq!(value & RAMECC_SEDCF, 0);
    assert_eq!(value & RAMECC_DOUBLE, RAMECC_DOUBLE);
    assert_eq!(ramecc_clear(0b111), 0, "each flag cleared");
    assert_eq!(ramecc_clear(0), 0b111, "each flag kept");
    for flags in 0..8 {
        assert_eq!(
            ramecc_clear(flags) & !0b111,
            0,
            "the reserved bits stay zero"
        );
    }
}

/// The registers and bits of the flash ECC of RM0433, sections 4.5.1 and 4.9.
/// @relation(SPH-CHIP-H7-044, scope=function, role=Verifies)
#[test]
fn the_flash_registers_and_bits_are_those_of_the_reference_manual() {
    assert_eq!(FLASH_KEYS, [0x4567_0123, 0xCDEF_89AB]);
    assert_eq!(
        (FLASH_KEYR, FLASH_CR, FLASH_SR, FLASH_CCR),
        (0x04, 0x0C, 0x10, 0x14)
    );
    assert_eq!(FLASH_BANK2, 0x100);
    assert_eq!(FLASH_ECC_IE, FLASH_SNECCERR | FLASH_DBECCERR);
    assert_eq!(FLASH_SNECCERR, 1 << 25);
    assert_eq!(FLASH_DBECCERR, 1 << 26);
    assert_eq!(FLASH_LOCK, 1);
}

/// @relation(SPH-CHIP-H7-044, SPH-PORT-087, scope=function, role=Verifies)
#[test]
fn a_double_error_of_the_flash_is_uncorrectable() {
    assert!(flash_report(FLASH_DBECCERR).uncorrectable);
    assert!(flash_report(FLASH_DBECCERR | FLASH_SNECCERR).uncorrectable);
    assert!(!flash_report(FLASH_SNECCERR).uncorrectable);
    assert!(!flash_report(0).uncorrectable);
    assert!(
        !flash_report(!FLASH_DBECCERR).uncorrectable,
        "the other flags"
    );
    assert_eq!(flash_report(FLASH_SNECCERR).corrected, 1);
    assert_eq!(flash_report(FLASH_DBECCERR).corrected, 0);
}

/// The reports of each status register add: one uncorrectable error makes the sum uncorrectable,
/// and the count saturates.
/// @relation(SPH-PORT-087, scope=function, role=Verifies)
#[test]
fn the_reports_add() {
    let one = ErrorReport {
        uncorrectable: false,
        corrected: 1,
    };
    let bad = ErrorReport {
        uncorrectable: true,
        corrected: 0,
    };
    assert_eq!(
        one.with(one),
        ErrorReport {
            uncorrectable: false,
            corrected: 2
        }
    );
    assert!(one.with(bad).uncorrectable);
    assert!(bad.with(one).uncorrectable);
    let full = ErrorReport {
        uncorrectable: false,
        corrected: u32::MAX,
    };
    assert_eq!(full.with(one).corrected, u32::MAX);
}

/// The interrupt positions of RM0433 table 147: `flash_it` at 11, and the RAMECC row at 152, which
/// names the signal of RAMECC3 `ramecc2_it`.
/// @relation(SPH-CHIP-H7-043, SPH-CHIP-H7-044, scope=function, role=Verifies)
#[test]
fn the_interrupts_are_those_of_the_vector_table() {
    assert_eq!(FLASH_IRQ, 11);
    assert_eq!(RAMECC_IRQ, 152);
}

/// The chip layer names the flash interrupt and the RAMECC interrupt as its fault interrupts, and
/// tells each source apart (SPH-SHIM-063).
/// @relation(SPH-CHIP-H7-043, SPH-CHIP-H7-044, scope=function, role=Verifies)
#[test]
fn the_fault_interrupts_are_the_flash_and_the_ramecc() {
    assert_eq!(FAULT_IRQS, [11, 152]);
    assert_eq!(fault_source(FLASH_IRQ), FaultSource::Flash);
    assert_eq!(fault_source(RAMECC_IRQ), FaultSource::Ramecc);
    for irq in [0, 10, 12, 28, 151, 153] {
        assert_eq!(fault_source(irq), FaultSource::Other, "{irq}");
    }
}

/// The ECC interrupts of a flash bank are set, and each other bit of FLASH_CRx keeps its value.
/// @relation(SPH-CHIP-H7-044, scope=function, role=Verifies)
#[test]
fn the_flash_ecc_interrupts_are_set_and_the_other_bits_kept() {
    for before in [0, 0x31, u32::MAX, 1 << 24] {
        let after = with_flash_ecc_interrupts(before);
        assert_eq!(after & FLASH_ECC_IE, FLASH_ECC_IE);
        assert_eq!(after & !FLASH_ECC_IE, before & !FLASH_ECC_IE, "{before:#x}");
    }
}

/// The step of the corrected errors passes with no corrected error since its last call, and fails
/// with one or more (SPH-PORT-087).
/// @relation(SPH-PORT-087, SPH-CHIP-H7-043, SPH-CHIP-H7-044, scope=function, role=Verifies)
#[test]
fn a_corrected_error_fails_the_step() {
    assert!(no_corrected_error(0));
    assert!(!no_corrected_error(1));
    assert!(!no_corrected_error(u32::MAX));
}

/// The register arrays of the target build reach 0xA4 of each unit: 42 words hold the status
/// register of monitor 5, the highest offset that the chip layer uses.
/// @relation(SPH-CHIP-H7-043, scope=function, role=Verifies)
#[test]
fn the_highest_register_of_a_unit_is_the_status_of_monitor_5() {
    assert_eq!(monitor_sr_offset(5), Some(0xA4));
    assert_eq!(41 * 4, 0xA4, "word 41 of 42");
}

/// The read-back accepts the RAMECC registers only with the value that the chip layer wrote, and
/// refuses each value with one bit changed (SPH-PORT-114).
/// @relation(SPH-PORT-114, SPH-CHIP-H7-043, scope=function, role=Verifies)
#[test]
fn the_ramecc_read_back_refuses_each_changed_bit() {
    assert!(ramecc_monitor_holds(RAMECC_MCR_VALUE));
    assert!(ramecc_unit_holds(RAMECC_IER_VALUE));
    for bit in 0..32 {
        let flip = 1u32 << bit;
        assert!(
            !ramecc_monitor_holds(RAMECC_MCR_VALUE ^ flip),
            "MxCR bit {bit}"
        );
        assert!(!ramecc_unit_holds(RAMECC_IER_VALUE ^ flip), "IER bit {bit}");
    }
}

/// The read-back of FLASH_CRx needs SNECCERRIE and DBECCERRIE, and ignores each other bit, which the
/// chip layer keeps (SPH-PORT-114).
/// @relation(SPH-PORT-114, SPH-CHIP-H7-044, scope=function, role=Verifies)
#[test]
fn the_flash_read_back_needs_both_ecc_interrupts() {
    for other in [0, FLASH_LOCK, !FLASH_ECC_IE] {
        assert!(flash_ecc_holds(other | FLASH_ECC_IE), "{other:#x}");
        assert!(!flash_ecc_holds(other & !FLASH_ECC_IE), "{other:#x}");
        assert!(
            !flash_ecc_holds((other | FLASH_ECC_IE) & !(1 << 25)),
            "no SNECCERRIE"
        );
        assert!(
            !flash_ecc_holds((other | FLASH_ECC_IE) & !(1 << 26)),
            "no DBECCERRIE"
        );
    }
}
