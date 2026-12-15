// @relation(SPH-CHIP-L4-001, SPH-CHIP-L4-027, SPH-CHIP-L4-029, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the facts that the chip layer states about the chip.
#![allow(missing_docs, reason = "test code")]

use hs_sophron_chip_stm32l4::{
    CHIP_NAME, DMA_ISOLATION, ISOLATES_EACH_PIN, Variant, clock_checks, has_device_id,
};

/// The chip layer names itself `stm32l4`, as a board declaration names it (SPH-BLD-034), and serves
/// two variants, of which only the STM32L431 runs each check of the chip (SPH-CHIP-L4-001).
/// @relation(SPH-CHIP-L4-001, scope=function, role=Verifies)
#[test]
fn the_chip_layer_serves_the_stm32l431_and_the_emulated_machine() {
    assert_eq!(CHIP_NAME, "stm32l4");
    assert!(has_device_id(Variant::Stm32l431));
    assert!(!has_device_id(Variant::Emulated));
    assert_ne!(
        clock_checks(Variant::Stm32l431),
        clock_checks(Variant::Emulated)
    );
}

/// The chip layer claims no DMA isolation (SPH-CHIP-L4-027).
/// @relation(SPH-CHIP-L4-027, scope=function, role=Verifies)
#[test]
fn the_chip_layer_claims_no_dma_isolation() {
    const _: () = assert!(!DMA_ISOLATION);
}

/// The chip layer isolates only whole GPIO ports (SPH-CHIP-L4-029).
/// @relation(SPH-CHIP-L4-029, scope=function, role=Verifies)
#[test]
fn the_chip_layer_isolates_only_whole_ports() {
    const _: () = assert!(!ISOLATES_EACH_PIN);
}
