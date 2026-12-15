// @relation(SPH-CHIP-L4-014, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::tests::model::Model;

/// The flags of a watchdog reset that the bootloader leaves are cleared with RMVF; each other bit of
/// RCC_CSR keeps its value (SPH-CHIP-L4-014).
/// @relation(SPH-CHIP-L4-014, scope=function, role=Verifies)
#[test]
fn the_flags_are_cleared() {
    let mut model = Model::bootloader();
    assert_eq!(
        model.get(RCC_CSR) & CSR_FLAGS,
        CSR_IWDGRSTF | CSR_PINRSTF,
        "the flags of the bootloader"
    );
    clear_reset_flags(&mut model);
    assert_eq!(model.get(RCC_CSR) & CSR_FLAGS, 0, "the flags are clear");
    assert_eq!(
        model.get(RCC_CSR) & !CSR_FLAGS,
        0x0000_0600,
        "LSI and MSISRANGE kept"
    );
}

/// The write sets RMVF, and keeps the bits below the flags as it read them (SPH-CHIP-L4-014).
/// @relation(SPH-CHIP-L4-014, scope=function, role=Verifies)
#[test]
fn the_write_sets_rmvf_and_keeps_the_other_bits() {
    let mut model = Model::after_reset();
    clear_reset_flags(&mut model);
    let csr = RCC_CSR.address();
    let written: Vec<u32> = model
        .writes
        .iter()
        .filter(|&&(address, _)| address == csr)
        .map(|&(_, value)| value)
        .collect();
    assert_eq!(written, [0x0000_0600 | CSR_RMVF]);
}

/// The flag bits are bits 31 to 24 of RCC_CSR, and RMVF is bit 23 (RM0394, section 6.4.29).
/// @relation(SPH-CHIP-L4-014, scope=function, role=Verifies)
#[test]
fn the_flags_are_bits_24_to_31_and_rmvf_is_bit_23() {
    assert_eq!(CSR_RMVF, 1 << 23);
    let each = CSR_LPWRRSTF
        | CSR_WWDGRSTF
        | CSR_IWDGRSTF
        | CSR_SFTRSTF
        | CSR_BORRSTF
        | CSR_PINRSTF
        | CSR_OBLRSTF
        | (1 << 24);
    assert_eq!(each, CSR_FLAGS);
    assert_eq!(CSR_IWDGRSTF, 1 << 29);
    assert_eq!(CSR_SFTRSTF, 1 << 28);
}
