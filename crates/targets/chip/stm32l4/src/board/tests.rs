// @relation(SPH-CHIP-L4-030, SPH-CHIP-L4-031, SPH-CHIP-L4-010, SPH-CHIP-L4-036, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use hs_sophron_shim_core::chip_steps_are_valid;

/// Only a 24 MHz crystal is served; another frequency or an external clock stops the build of the
/// board (SPH-CHIP-L4-010).
/// @relation(SPH-CHIP-L4-010, scope=function, role=Verifies)
#[test]
fn only_a_24_mhz_crystal_is_served() {
    assert_eq!(
        oscillator(24_000_000, "crystal"),
        Some(Oscillator {
            frequency_hz: 24_000_000
        })
    );
    assert_eq!(oscillator(24_000_000, "external"), None);
    assert_eq!(oscillator(8_000_000, "crystal"), None);
    assert_eq!(oscillator(48_000_000, "crystal"), None);
}

/// The 24 MHz crystal runs the PLL from the HSE, and a board that states no oscillator runs it from
/// the HSI16 (SPH-CHIP-L4-010, SPH-CHIP-L4-036).
/// @relation(SPH-CHIP-L4-010, SPH-CHIP-L4-036, scope=function, role=Verifies)
#[test]
fn the_oscillator_of_the_board_selects_the_pll_source() {
    assert_eq!(
        pll_source(oscillator(24_000_000, "crystal")),
        PllSource::Hse
    );
    assert_eq!(pll_source(None), PllSource::Hsi16);
    const { assert!(matches!(pll_source(None), PllSource::Hsi16)) };
}

/// The self-test list holds one image CRC step with a part of 1024 bytes and a bound of 600 µs, which
/// the shim core accepts (SPH-CHIP-L4-031).
/// @relation(SPH-CHIP-L4-031, scope=function, role=Verifies)
#[test]
fn the_self_test_list_holds_the_image_crc_step() {
    assert!(chip_steps_are_valid(&SELF_TEST_STEPS));
    let [step] = SELF_TEST_STEPS;
    assert_eq!(step.kind, StepKind::ImageCrc { part_bytes: 1024 });
    assert_eq!(step.bound_us, 600);
}

/// The safe state does not start the system bootloader, and no line of EXTI goes to a task
/// (SPH-CHIP-L4-030).
/// @relation(SPH-CHIP-L4-030, scope=function, role=Verifies)
#[test]
fn the_safe_state_halts_and_no_line_is_served() {
    const { assert!(!STARTS_ROM_BOOTLOADER) };
    assert_eq!(interrupt_line("exti", "gpiob", 5, "rising", 23), None);
}
