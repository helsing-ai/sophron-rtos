// @relation(SPH-CHIP-L4-015, SPH-CHIP-L4-032, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::indexing_slicing,
    clippy::expect_used,
    reason = "test code panics to report a failure"
)]
use super::*;
use crate::clocks::APB1ENR1_PWREN;
use crate::registers::{PWR_CR1, RCC_APB1ENR1, RCC_BDCR};
use crate::tests::model::{CR1_RESET, Model};

/// The access sets DBP and the clocks of PWR and of the RTC registers, keeps the voltage range and
/// each other clock, and writes no bit of RCC_BDCR, so that the backup domain keeps its content.
/// @relation(SPH-CHIP-L4-015, SPH-CHIP-L4-032, scope=function, role=Verifies)
#[test]
fn the_backup_domain_opens_with_no_write_of_bdcr() {
    let mut model = Model::bootloader();
    let other_clock = 1 << 25;
    model.set(RCC_APB1ENR1, other_clock);
    model.set(PWR_CR1, CR1_RESET);
    open_backup_domain(&mut model);
    assert_eq!(model.get(PWR_CR1), CR1_RESET | CR1_DBP);
    assert_eq!(
        model.get(RCC_APB1ENR1),
        other_clock | APB1ENR1_PWREN | APB1ENR1_RTCAPBEN
    );
    assert!(
        model
            .writes
            .iter()
            .all(|(address, _)| *address != RCC_BDCR.address()),
        "{:?}",
        model.writes
    );
}

/// The clock of PWR is on before the write of DBP (RM0394, section 5.1.5, steps 1 and 2).
/// @relation(SPH-CHIP-L4-015, scope=function, role=Verifies)
#[test]
fn the_power_clock_comes_before_dbp() {
    let mut model = Model::bootloader();
    open_backup_domain(&mut model);
    let clock = model
        .writes
        .iter()
        .position(|(address, value)| {
            *address == RCC_APB1ENR1.address() && value & APB1ENR1_PWREN != 0
        })
        .expect("the clock of PWR");
    let dbp = model
        .writes
        .iter()
        .position(|(address, value)| *address == PWR_CR1.address() && value & CR1_DBP != 0)
        .expect("DBP");
    assert!(clock < dbp);
}
