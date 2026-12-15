// @relation(SPH-CHIP-L4-007, SPH-CHIP-L4-019, SPH-CHIP-L4-008, SPH-CHIP-L4-020, SPH-CHIP-L4-034, SPH-CHIP-L4-009, SPH-CHIP-L4-012, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// A Cortex-M4 r0p1, as RM0394 names the core of the STM32L431 (section 47.2).
const CPUID_R0P1: u32 = 0x410F_C241;

/// The STM32L431 passes with each REV_ID of RM0394 (0x1000, 0x1001, 0x2001), and another line or
/// another processor fails (SPH-CHIP-L4-007).
/// @relation(SPH-CHIP-L4-007, scope=function, role=Verifies)
#[test]
fn the_stm32l431_passes_and_each_other_chip_fails() {
    for rev_id in [0x1000_u32, 0x1001, 0x2001] {
        let idcode = (rev_id << 16) | 0x435;
        assert!(identity_holds(Variant::Stm32l431, CPUID_R0P1, idcode));
    }
    assert!(
        !identity_holds(Variant::Stm32l431, CPUID_R0P1, 0x1000_0461),
        "an STM32L475"
    );
    assert!(
        !identity_holds(Variant::Stm32l431, CPUID_R0P1, 0x1000_0464),
        "an STM32L41x"
    );
    assert!(
        !identity_holds(Variant::Stm32l431, 0x410F_C270, 0x1000_0435),
        "a Cortex-M7"
    );
    assert!(
        !identity_holds(Variant::Stm32l431, 0x410F_D210, 0x1000_0435),
        "a Cortex-M33"
    );
    assert!(
        !identity_holds(Variant::Stm32l431, CPUID_R0P1, 0),
        "no DBGMCU"
    );
}

/// The emulated variant accepts a Cortex-M4 with a DBGMCU_IDCODE of zero only, and the variant of the
/// STM32L431 never accepts zero (SPH-CHIP-L4-008).
/// @relation(SPH-CHIP-L4-008, scope=function, role=Verifies)
#[test]
fn the_emulated_machine_passes_only_as_its_own_variant() {
    let qemu_cpuid = 0x410F_C240;
    assert!(identity_holds(Variant::Emulated, qemu_cpuid, 0));
    assert!(
        !identity_holds(Variant::Emulated, qemu_cpuid, 0x1000_0435),
        "a real STM32L431"
    );
    assert!(
        !identity_holds(Variant::Emulated, 0x410F_C270, 0),
        "a Cortex-M7"
    );
    assert!(!identity_holds(Variant::Stm32l431, qemu_cpuid, 0));
}

/// The ID of the three words keeps their order, bit 0 of the ID in bit 0 of the first word, and an
/// erased value gives none (SPH-CHIP-L4-019).
/// @relation(SPH-CHIP-L4-019, scope=function, role=Verifies)
#[test]
fn the_unique_id_keeps_its_words_and_refuses_an_erased_value() {
    let id = device_id_of([0x0034_0021, 0x3436_5104, 0x2032_3730]);
    let words = id.map(|id| (id.words(), id.bits()));
    assert_eq!(
        words,
        Some(([0x0034_0021, 0x3436_5104, 0x2032_3730, 0], 96)),
        "a valid unique ID"
    );
    assert_eq!(device_id_of([0; 3]), None);
    assert_eq!(device_id_of([u32::MAX; 3]), None);
    assert_eq!(UID_BASE, 0x1FFF_7590);
}

/// Only the STM32L431 has a unique ID that the chip layer reads; the emulated machine maps no system
/// memory there (SPH-CHIP-L4-019, SPH-CHIP-L4-020). The match has no wildcard, so a new variant fails the
/// build of the test until the test names it.
/// @relation(SPH-CHIP-L4-019, SPH-CHIP-L4-020, scope=function, role=Verifies)
#[test]
fn only_the_stm32l431_reads_a_unique_id() {
    for variant in [Variant::Stm32l431, Variant::Emulated] {
        let expected = match variant {
            Variant::Stm32l431 => true,
            Variant::Emulated => false,
        };
        assert_eq!(has_device_id(variant), expected);
    }
}

/// The calibration of VREFINT is the upper half-word of the word at 0x1FFF75A8, inside the factory
/// data (SPH-CHIP-L4-034).
/// @relation(SPH-CHIP-L4-034, scope=function, role=Verifies)
#[test]
fn the_vrefint_calibration_is_the_upper_half_word() {
    assert_eq!(VREFINT_CAL, 0x1FFF_75AA);
    assert_eq!(
        vrefint_of(0x067E_0414),
        0x067E,
        "the half-word at 0x1FFF75AA"
    );
}

/// The kernel image of the STM32L431 runs each wait of the clock setting, and only the emulated
/// machine skips the read-back of the wait states and the wait for HSERDY (SPH-CHIP-L4-009,
/// SPH-CHIP-L4-012). The match has no wildcard, so a new variant fails the build of the test.
/// @relation(SPH-CHIP-L4-009, SPH-CHIP-L4-012, scope=function, role=Verifies)
#[test]
fn only_the_emulated_machine_skips_a_clock_wait() {
    for variant in [Variant::Stm32l431, Variant::Emulated] {
        let checks = clock_checks(variant);
        let expected = match variant {
            Variant::Stm32l431 => (true, true),
            Variant::Emulated => (false, false),
        };
        assert_eq!((checks.wait_states, checks.hse_ready), expected);
    }
}
