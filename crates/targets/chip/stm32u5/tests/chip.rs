// @relation(SPH-CHIP-U5-001, SPH-CHIP-U5-003, SPH-CHIP-U5-019, SPH-PORT-058, SPH-PORT-062, SPH-SUP-010, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the facts that the chip layer states about the chip, against its source.
#![allow(missing_docs, reason = "test code")]

/// The register access of the target build.
const TARGET: &str = include_str!("../src/target.rs");

/// The peripherals that the STM32U575 lacks or that the chip layer does not use: AES, SAES, HASH, PKA
/// and OTFDEC1 at their Secure aliases (RM0456, table 6).
const UNUSED: [(&str, &str); 5] = [
    ("AES", "0x520C_0000"),
    ("HASH", "0x520C_0400"),
    ("SAES", "0x520C_0C00"),
    ("PKA", "0x520C_2000"),
    ("OTFDEC", "0x520C_5000"),
];

/// @relation(SPH-CHIP-U5-001, SPH-PORT-058, scope=function, role=Verifies)
#[test]
fn the_chip_layer_uses_no_cryptographic_peripheral() {
    for (name, base) in UNUSED {
        assert!(
            !TARGET.contains(base),
            "the chip layer uses {name} at {base}"
        );
    }
}

/// Each peripheral base of the register access is a Secure alias: bit 28 set in the peripheral
/// area 0x40000000 to 0x5FFFFFFF (SPH-CHIP-U5-003).
/// @relation(SPH-CHIP-U5-003, scope=function, role=Verifies)
#[test]
fn each_peripheral_is_reached_through_its_secure_alias() {
    let mut found = 0;
    for word in TARGET.split(|c: char| !c.is_ascii_hexdigit() && c != '_' && c != 'x') {
        let Some(hex) = word.strip_prefix("0x") else {
            continue;
        };
        let Ok(value) = u32::from_str_radix(&hex.replace('_', ""), 16) else {
            continue;
        };
        if (0x4000_0000..0x6000_0000).contains(&value) {
            assert_eq!(
                value & 0x1000_0000,
                0x1000_0000,
                "0x{value:08x} is not a Secure alias"
            );
            found += 1;
        }
    }
    assert!(found > 10, "the register access names its peripherals");
}

/// The chip layer claims no DMA isolation (SPH-CHIP-U5-019).
/// @relation(SPH-CHIP-U5-019, SPH-PORT-062, scope=function, role=Verifies)
#[test]
fn the_chip_layer_claims_no_dma_isolation() {
    const _: () = assert!(!hs_sophron_chip_stm32u5::DMA_ISOLATION);
}

/// The chip layer names itself `stm32u5`, as the board declaration names it (SPH-BLD-034).
/// @relation(SPH-CHIP-U5-001, scope=function, role=Verifies)
#[test]
fn the_chip_layer_name_is_stm32u5() {
    assert_eq!(hs_sophron_chip_stm32u5::CHIP_NAME, "stm32u5");
}

/// Gives the position of `step` in the register access, and fails when it is not there.
fn position_of(step: &str) -> usize {
    let position = TARGET.find(step);
    assert!(position.is_some(), "the register access has no `{step}`");
    position.unwrap_or_default()
}

/// PLL1MBOOST accepts a write only while PLL1 and the EPOD booster are both off (RM0456, section
/// 11.8.9), so the write of RCC_PLL1CFGR comes after the waits for PLL1RDY and BOOSTRDY to read 0
/// (SPH-CHIP-U5-006).
/// @relation(SPH-CHIP-U5-006, scope=function, role=Verifies)
#[test]
fn pll1cfgr_is_written_after_pll1_and_the_booster_stop() {
    let pll1_off = position_of("wait_for(RCC_CR, CR_PLL1RDY, 0)");
    let boost_clear = position_of("PWR_VOSR.modify(VOSR_BOOSTEN, 0)");
    let boost_off = position_of("wait_for(PWR_VOSR, VOSR_BOOSTRDY, 0)");
    let write = position_of("RCC_PLL1CFGR.write(");
    assert!(pll1_off < write, "PLL1RDY reads 0 before the write");
    assert!(boost_clear < boost_off, "BOOSTEN clears before the wait");
    assert!(boost_off < write, "BOOSTRDY reads 0 before the write");
}

/// The register access has no loop without a bound other than the halt of the safe state: each wait
/// for a status of the hardware is a bounded poll (SPH-CHIP-U5-006, SPH-CHIP-U5-011).
/// @relation(SPH-CHIP-U5-006, SPH-CHIP-U5-011, scope=function, role=Verifies)
#[test]
fn each_wait_of_the_register_access_has_a_bound() {
    assert!(
        !TARGET
            .lines()
            .any(|line| line.trim_start().starts_with("while ")),
        "a while loop in target.rs"
    );
    let unbounded: Vec<&str> = TARGET
        .lines()
        .filter(|line| line.contains("HA-ALLOW(HA-BOUNDED-LOOP)"))
        .collect();
    assert!(
        matches!(unbounded.as_slice(), [halt] if halt.contains("the safe state does not end")),
        "the one unbounded loop is the halt of the safe state: {unbounded:?}"
    );
}
