// @relation(SPH-CHIP-L4-013, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::tests::model::Model;

/// The state of a bootloader that cleared each sleep-mode clock enable before it started the image,
/// so TIM2 has no clock in Sleep mode.
fn bootloader_with_cleared_sleep_clocks() -> Model {
    let mut model = Model::bootloader();
    for (register, _) in SLEEP_CLOCK_RESETS {
        model.set(register, 0);
    }
    model
}

/// Each register holds its reset value after the write, from a state with each enable cleared
/// (SPH-CHIP-L4-013).
/// @relation(SPH-CHIP-L4-013, scope=function, role=Verifies)
#[test]
fn each_sleep_clock_register_gets_its_reset_value() {
    let mut model = bootloader_with_cleared_sleep_clocks();
    restore_sleep_clocks(&mut model);
    for (register, value) in SLEEP_CLOCK_RESETS {
        assert_eq!(
            model.get(register),
            value,
            "register {:#x}",
            register.address()
        );
    }
}

/// TIM2 counts in Sleep mode after the write: RCC_APB1SMENR1.TIM2SMEN, bit 0, is 1 (SPH-CHIP-L4-013).
/// @relation(SPH-CHIP-L4-013, scope=function, role=Verifies)
#[test]
fn tim2_has_its_clock_in_sleep_mode() {
    const TIM2SMEN: u32 = 1;
    let mut model = bootloader_with_cleared_sleep_clocks();
    assert_eq!(
        model.get(RCC_APB1SMENR1) & TIM2SMEN,
        0,
        "the bootloader cleared it"
    );
    restore_sleep_clocks(&mut model);
    assert_eq!(model.get(RCC_APB1SMENR1) & TIM2SMEN, TIM2SMEN);
}

/// The values are the reset values of RM0394 Rev 5, at the offsets of sections 6.4.21 to 6.4.26
/// (SPH-CHIP-L4-013).
/// @relation(SPH-CHIP-L4-013, scope=function, role=Verifies)
#[test]
fn the_table_holds_the_offsets_and_the_reset_values_of_the_manual() {
    let offsets: Vec<(usize, u32)> = SLEEP_CLOCK_RESETS
        .iter()
        .map(|&(register, value)| (register.address() - RCC, value))
        .collect();
    assert_eq!(
        offsets,
        [
            (0x68, 0x0001_1303),
            (0x6C, 0x0005_229F),
            (0x70, 0x0000_0100),
            (0x78, 0xF7E6_CE31),
            (0x7C, 0x0000_0025),
            (0x80, 0x0023_5C01),
        ]
    );
}

/// The write touches only the sleep-mode registers, each one time (SPH-CHIP-L4-013).
/// @relation(SPH-CHIP-L4-013, scope=function, role=Verifies)
#[test]
fn only_the_sleep_clock_registers_are_written() {
    let mut model = bootloader_with_cleared_sleep_clocks();
    model.writes.clear();
    restore_sleep_clocks(&mut model);
    let written: Vec<usize> = model.writes.iter().map(|&(address, _)| address).collect();
    let expected: Vec<usize> = SLEEP_CLOCK_RESETS
        .iter()
        .map(|&(r, _)| r.address())
        .collect();
    assert_eq!(written, expected);
}

/// The value of RCC_APB2SMENR is the sum of the bits of its bit map in RM0394, section 6.4.26: each
/// peripheral of APB2 that the STM32L431 and the STM32L433 have. The value that the section states,
/// 0x0235 7C01, sets reserved bits 13, 18, 20 and 25 and clears TIM16SMEN (SPH-CHIP-L4-013).
/// @relation(SPH-CHIP-L4-013, scope=function, role=Verifies)
#[test]
fn the_apb2_value_is_the_sum_of_its_bit_map() {
    const SYSCFGSMEN: u32 = 1;
    const SDMMC1SMEN: u32 = 1 << 10;
    const TIM1SMEN: u32 = 1 << 11;
    const SPI1SMEN: u32 = 1 << 12;
    const USART1SMEN: u32 = 1 << 14;
    const TIM15SMEN: u32 = 1 << 16;
    const TIM16SMEN: u32 = 1 << 17;
    const SAI1SMEN: u32 = 1 << 21;
    let bit_map = SYSCFGSMEN
        | SDMMC1SMEN
        | TIM1SMEN
        | SPI1SMEN
        | USART1SMEN
        | TIM15SMEN
        | TIM16SMEN
        | SAI1SMEN;
    let value = SLEEP_CLOCK_RESETS
        .iter()
        .find(|&&(register, _)| register == RCC_APB2SMENR)
        .map(|&(_, value)| value);
    assert_eq!(value, Some(bit_map));
    assert_ne!(bit_map, 0x0235_7C01, "the misprinted value of the section");
}
