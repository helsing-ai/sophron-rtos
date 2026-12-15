// @relation(SPH-CHIP-RP2350-012, SPH-CHIP-RP2350-013, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::expect_used,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;
use crate::access::ENDPOINTS;
use hs_sophron_table::RegionEntry;

/// @relation(SPH-CHIP-RP2350-012, SPH-CHIP-RP2350-013, scope=function, role=Verifies)
#[test]
fn core_1_passes_only_its_banks_the_shared_bank_the_rom_and_the_flash() {
    for bank in 0..10 {
        let value = memory_access(sram(bank)).expect("a bank register");
        let wanted = CORE1_BANKS.contains(&bank) || bank == SHARED_BANK;
        assert_eq!(core1_passes(value), wanted, "SRAM{bank}");
    }
    assert!(core1_passes(memory_access(ROM).expect("ROM")));
    assert!(core1_passes(memory_access(XIP_MAIN).expect("XIP")));
    assert_eq!(
        memory_access(TIMER1),
        None,
        "TIMER1 is not a memory register"
    );
}

/// @relation(SPH-CHIP-RP2350-013, scope=function, role=Verifies)
#[test]
fn core_0_keeps_its_banks_and_the_shared_bank_and_loses_the_banks_of_core_1() {
    for bank in 0..10 {
        let value = memory_access(sram(bank)).expect("a bank register");
        let core0 = value & BUS_CORE0 != 0 && value & BUS_SP != 0;
        assert_eq!(core0, !CORE1_BANKS.contains(&bank), "SRAM{bank}");
        assert_eq!(value & BUS_DMA, 0, "the DMA passes no bank of SRAM{bank}");
    }
}

/// @relation(SPH-CHIP-RP2350-013, scope=function, role=Verifies)
#[test]
fn core_1_passes_timer1_and_no_other_peripheral() {
    for endpoint in ENDPOINTS {
        let value = peripheral_access(endpoint.offset, 0xff);
        let timer1 = endpoint.offset == TIMER1;
        assert_eq!(core1_passes(value), timer1, "0x{:03x}", endpoint.offset);
    }
    assert!(!core1_passes(peripheral_access(CORESIGHT_PERIPH, 0xff)));
}

/// @relation(SPH-CHIP-RP2350-013, scope=function, role=Verifies)
#[test]
fn core_1_passes_no_register_from_rom_to_xip_aux_outside_its_domain() {
    let mut offset = FIRST_BUS;
    while offset <= LAST_BUS {
        let value = domain_value(offset, 0xff);
        let memory = memory_access(offset).is_some_and(core1_passes);
        assert_eq!(
            core1_passes(value),
            memory || offset == TIMER1,
            "0x{offset:03x}"
        );
        offset += 4;
    }
    // PSM, WATCHDOG, POWMAN, RESETS, CLOCKS and the self-hosted debug window stay closed to core 1.
    for closed in [0x0dc, 0x0d8, 0x0b0, 0x064, 0x0c0, CORESIGHT_PERIPH] {
        assert!(!core1_passes(domain_value(closed, 0xff)), "0x{closed:03x}");
    }
}

/// @relation(SPH-CHIP-RP2350-005, SPH-CHIP-RP2350-013, scope=function, role=Verifies)
#[test]
fn the_domain_word_keeps_the_bus_permission_of_core_0_and_carries_the_password() {
    let uart0 = RegionEntry {
        base: 0x4007_0000,
        size: 0x1000,
        attributes: hs_sophron_table::REGION_DEVICE,
    };
    let word = domain_word(0x0a0, 0xfc, &[uart0]);
    assert_eq!(word & 0xffff_0000, PASSWORD);
    assert_ne!(
        word & BUS_SU,
        0,
        "the device region opens UART0 to tasks of core 0"
    );
    assert!(!core1_passes(word), "core 1 does not pass UART0");
    let closed = domain_word(0x0a4, 0xfc, &[uart0]);
    assert_eq!(closed & BUS_SU, 0, "UART1 is closed to tasks");
    let timer1 = domain_word(TIMER1, 0xfc, &[]);
    assert!(core1_passes(timer1));
    assert_ne!(
        timer1 & BUS_CORE0,
        0,
        "core 0 keeps TIMER1 for the next boot"
    );
}

/// @relation(SPH-CHIP-RP2350-013, scope=function, role=Verifies)
#[test]
fn the_read_back_compares_the_access_bits_and_not_the_password() {
    assert!(reads_back(PASSWORD | 0x3b, 0x3b));
    assert!(!reads_back(PASSWORD | 0x3b, 0xff));
    assert_eq!(LOCK_CORE1_DMA, 0b110);
}
