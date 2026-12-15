// @relation(SPH-CHIP-L4-009, SPH-CHIP-L4-006, SPH-CHIP-L4-011, SPH-CHIP-L4-012, SPH-CHIP-L4-010, SPH-CHIP-L4-036, SPH-CHIP-L4-037, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::indexing_slicing,
    clippy::expect_used,
    reason = "test arithmetic and indexing"
)]
use super::*;
use crate::registers::{FLASH_ACR, PWR_CR1, RCC_CFGR, RCC_CR, RCC_PLLCFGR};
use crate::tests::model::{Broken, CR1_RANGE2, CR1_RESET, Model, SOURCES, SW_MSI, state_with};

/// Gives the bits `shift` to `shift + width - 1` of `value`.
fn field(value: u32, shift: u32, width: u32) -> u32 {
    (value >> shift) & ((1 << width) - 1)
}

/// Gives the frequency of PLLCLK from an input of `input_hz` for a value of RCC_PLLCFGR (RM0394,
/// section 6.4.4).
fn pllclk_hz(input_hz: u32, pllcfgr: u32) -> u32 {
    let m = field(pllcfgr, 4, 3) + 1;
    let n = field(pllcfgr, 8, 7);
    let r = 2 * (field(pllcfgr, 25, 2) + 1);
    input_hz / m * n / r
}

/// The PLL takes the HSE with PLLM = 3, PLLN = 20 and PLLR = 2, inside each limit of DS11453, table
/// 52: input 4 to 16 MHz, VCO 96 to 344 MHz, output at most 80 MHz (SPH-CHIP-L4-010).
/// @relation(SPH-CHIP-L4-009, SPH-CHIP-L4-010, scope=function, role=Verifies)
#[test]
fn the_pll_gives_80_mhz_from_the_24_mhz_crystal_inside_its_limits() {
    let cfgr = PLLCFGR_VALUE;
    assert_eq!(field(cfgr, 0, 2), 0b11, "PLLSRC = HSE");
    let m = field(cfgr, 4, 3) + 1;
    let n = field(cfgr, 8, 7);
    assert_eq!((m, n), (PLL_M, PLL_N));
    let input = HSE_HZ / m;
    let vco = input * n;
    assert!(
        (4_000_000..=16_000_000).contains(&input),
        "PLL input {input}"
    );
    assert!((96_000_000..=344_000_000).contains(&vco), "VCO {vco}");
    assert!((8..=86).contains(&n), "PLLN inside 8 to 86");
    assert_eq!(pllclk_hz(HSE_HZ, cfgr), SYSCLK_HZ);
    assert_eq!(SYSCLK_HZ, 80_000_000);
}

/// RCC_PLLCFGR enables the PLLCLK output, which feeds SYSCLK, and no other output (SPH-CHIP-L4-010).
/// @relation(SPH-CHIP-L4-010, scope=function, role=Verifies)
#[test]
fn the_pll_enables_only_its_system_clock_output() {
    let cfgr = PLLCFGR_VALUE;
    assert_eq!(field(cfgr, 24, 1), 1, "PLLREN: the PLLCLK output");
    assert_eq!(field(cfgr, 16, 1), 0, "PLLPEN clear");
    assert_eq!(field(cfgr, 20, 1), 0, "PLLQEN clear");
}

/// TIM2 counts at 1 MHz: the timer clock is PCLK1 at a prescaler of 1, divided by PSC + 1
/// (SPH-CHIP-L4-016).
/// @relation(SPH-CHIP-L4-016, scope=function, role=Verifies)
#[test]
fn the_timer_prescaler_gives_1_mhz() {
    assert_eq!(TIMER_HZ, SYSCLK_HZ);
    assert_eq!(TIMER_HZ / (TIMER_PRESCALER + 1), 1_000_000);
    const { assert!(TIMER_PRESCALER <= 0xFFFF, "PSC has 16 bits") };
}

/// Four wait states serve 80 MHz in range 1 (RM0394, table 9: 4 WS up to 80 MHz), the prefetch is on
/// (ES0318 erratum 2.2.16), and the write keeps the caches and each other bit (SPH-CHIP-L4-012,
/// SPH-CHIP-L4-037).
/// @relation(SPH-CHIP-L4-012, SPH-CHIP-L4-037, scope=function, role=Verifies)
#[test]
fn the_wait_states_are_four_with_the_prefetch_and_the_caches_keep_their_state() {
    assert_eq!(FLASH_LATENCY, 4);
    assert_eq!(ACR_PRFTEN, 1 << 8);
    assert_eq!(flash_acr(0x0000_0600), 0x0000_0704, "ICEN and DCEN kept");
    assert_eq!(
        flash_acr(0x0000_0607),
        0x0000_0704,
        "reserved values replaced"
    );
    assert_eq!(flash_acr(0x0000_0100), 0x0000_0104, "PRFTEN stays set");
    assert_eq!(flash_acr(0), 0x0000_0104, "PRFTEN set from a clear value");
    assert_eq!(
        flash_acr(0x0000_6600),
        0x0000_6704,
        "RUN_PD and SLEEP_PD kept"
    );
}

/// From each earlier state, the clock setting of each source ends with the prefetch on
/// (SPH-CHIP-L4-037).
/// @relation(SPH-CHIP-L4-037, scope=function, role=Verifies)
#[test]
fn each_clock_setting_ends_with_the_prefetch_on() {
    for (source, pll) in [
        (SW_MSI, PllSource::Hse),
        (SW_HSI16, PllSource::Hsi16),
        (SW_PLL, PllSource::Hse),
    ] {
        let mut model = state_with(source, CR1_RESET, 0);
        assert_eq!(model.get(FLASH_ACR) & ACR_PRFTEN, 0, "the reset value");
        assert_eq!(configure_clocks(&mut model, ALL_CHECKS, pll), Ok(()));
        assert_eq!(
            model.get(FLASH_ACR) & ACR_PRFTEN,
            ACR_PRFTEN,
            "source {source}"
        );
    }
}

/// The bound of the HSE is at least 100 ms at the fastest HSI16 of DS11453, table 48 (16 MHz +1.5 %)
/// and one read for each cycle (SPH-CHIP-L4-009).
/// @relation(SPH-CHIP-L4-009, scope=function, role=Verifies)
#[test]
fn the_hse_bound_is_at_least_100_ms() {
    let fastest_hz: u64 = 16_240_000;
    let bound_us = u64::from(HSE_POLLS) * 1_000_000 / fastest_hz;
    assert!(bound_us >= 100_000, "{bound_us} µs");
}

/// From the state of the bootloader (SYSCLK from the PLL on the HSE), the sequence ends with SYSCLK
/// from the PLL with the setting of SPH-CHIP-L4-010, four wait states and range 1, and breaks no rule of
/// RM0394 on the way: the PLL takes its setting only while stopped (SPH-CHIP-L4-006).
/// @relation(SPH-CHIP-L4-009, SPH-CHIP-L4-006, SPH-CHIP-L4-010, scope=function, role=Verifies)
#[test]
fn the_bootloader_state_ends_at_80_mhz_from_the_pll() {
    let mut model = Model::bootloader();
    assert_eq!(
        configure_clocks(&mut model, ALL_CHECKS, PllSource::Hse),
        Ok(())
    );
    assert_eq!(model.broken, []);
    assert_eq!(model.sysclk(), SW_PLL);
    assert_eq!(model.get(RCC_PLLCFGR), PLLCFGR_VALUE);
    assert_eq!(model.get(FLASH_ACR) & ACR_LATENCY, FLASH_LATENCY);
    assert_eq!(model.get(PWR_CR1) & CR1_VOS, VOS_RANGE1);
    let prescalers = CFGR_HPRE | CFGR_PPRE1 | CFGR_PPRE2;
    assert_eq!(
        model.get(RCC_CFGR) & prescalers,
        0,
        "each prescaler divides by 1"
    );
    assert_eq!(model.get(RCC_CR) & CR_HSEBYP, 0, "the HSE in crystal mode");
}

/// The sequence passes through the HSI16 and stops the PLL before it writes RCC_PLLCFGR, in the
/// order of RM0394, section 6.2.5 (SPH-CHIP-L4-006).
/// @relation(SPH-CHIP-L4-006, scope=function, role=Verifies)
#[test]
fn the_pll_stops_before_its_setting_is_written() {
    let mut model = Model::bootloader();
    assert_eq!(
        configure_clocks(&mut model, ALL_CHECKS, PllSource::Hse),
        Ok(())
    );
    let pllcfgr = RCC_PLLCFGR.address();
    let cr = RCC_CR.address();
    let cfgr = RCC_CFGR.address();
    let write_of = model
        .writes
        .iter()
        .position(|&(address, _)| address == pllcfgr)
        .expect("RCC_PLLCFGR written");
    let stop = model
        .writes
        .iter()
        .position(|&(address, value)| address == cr && value & CR_PLLON == 0)
        .expect("PLLON cleared");
    let to_hsi = model
        .writes
        .iter()
        .position(|&(address, value)| address == cfgr && value & CFGR_SW == SW_HSI16)
        .expect("SW = HSI16");
    assert!(to_hsi < stop && stop < write_of);
}

/// From each SYSCLK source, in range 1 or range 2, and with 0 or 4 wait states, the sequence ends at
/// the same state and breaks no rule: it assumes no reset value (SPH-CHIP-L4-006, SPH-CHIP-L4-011,
/// SPH-CHIP-L4-012).
/// @relation(SPH-CHIP-L4-006, SPH-CHIP-L4-011, SPH-CHIP-L4-012, scope=function, role=Verifies)
#[test]
fn each_earlier_state_ends_at_the_same_clock_tree() {
    for source in SOURCES {
        for cr1 in [CR1_RESET, CR1_RANGE2] {
            for latency in [0, FLASH_LATENCY] {
                let mut model = state_with(source, cr1, latency);
                assert_eq!(
                    configure_clocks(&mut model, ALL_CHECKS, PllSource::Hse),
                    Ok(()),
                    "source {source}"
                );
                assert_eq!(model.broken, [], "source {source}, cr1 {cr1:#x}");
                assert_eq!(model.sysclk(), SW_PLL);
                assert_eq!(model.get(RCC_PLLCFGR), PLLCFGR_VALUE);
                assert_eq!(model.get(PWR_CR1) & CR1_VOS, VOS_RANGE1);
            }
        }
    }
}

/// The wait states are set and read back before the first change of the clock source (SPH-CHIP-L4-012).
/// @relation(SPH-CHIP-L4-012, scope=function, role=Verifies)
#[test]
fn the_wait_states_come_before_each_clock_switch() {
    let mut model = state_with(SW_MSI, CR1_RESET, 0);
    assert_eq!(
        configure_clocks(&mut model, ALL_CHECKS, PllSource::Hse),
        Ok(())
    );
    let acr = FLASH_ACR.address();
    let cfgr = RCC_CFGR.address();
    let latency = model
        .writes
        .iter()
        .position(|&(address, value)| address == acr && value & ACR_LATENCY == FLASH_LATENCY)
        .expect("LATENCY written");
    let first_switch = model
        .writes
        .iter()
        .position(|&(address, _)| address == cfgr)
        .expect("RCC_CFGR written");
    assert!(latency < first_switch);
}

/// A bypass of the HSE that earlier code left is cleared with the HSE stopped, and the HSE then
/// starts in crystal mode (SPH-CHIP-L4-009, SPH-CHIP-L4-006).
/// @relation(SPH-CHIP-L4-009, SPH-CHIP-L4-006, scope=function, role=Verifies)
#[test]
fn a_bypass_left_by_earlier_code_is_cleared() {
    let mut model = state_with(SW_HSI16, CR1_RESET, 0);
    let cr = model.get(RCC_CR) | CR_HSEON | CR_HSERDY | CR_HSEBYP;
    model.set(RCC_CR, cr);
    assert_eq!(
        configure_clocks(&mut model, ALL_CHECKS, PllSource::Hse),
        Ok(())
    );
    assert_eq!(model.broken, []);
    assert_eq!(model.get(RCC_CR) & CR_HSEBYP, 0);
    assert_eq!(model.sysclk(), SW_PLL);
}

/// Each step that does not complete within its bound gives its fault, and the sequence stops there:
/// the caller commands the safe state (SPH-CHIP-L4-009, SPH-CHIP-L4-011, SPH-CHIP-L4-012).
/// @relation(SPH-CHIP-L4-009, SPH-CHIP-L4-011, SPH-CHIP-L4-012, scope=function, role=Verifies)
#[test]
fn each_step_that_does_not_complete_gives_its_fault() {
    fn bootloader_with(fault: fn(&mut Model)) -> Model {
        let mut model = Model::bootloader();
        model.set(FLASH_ACR, crate::tests::model::ACR_RESET);
        fault(&mut model);
        model
    }
    type Inject = fn(&mut Model);
    let cases: [(Inject, ClockFault); 8] = [
        (
            |model| model.flash_ignores_writes = true,
            ClockFault::WaitStates,
        ),
        (|model| model.vosf_stuck = true, ClockFault::Voltage),
        (|model| model.hsi_dead = true, ClockFault::Hsi16),
        (
            |model| model.hsi_switch_stuck = true,
            ClockFault::SwitchToHsi16,
        ),
        (|model| model.pll_stuck_on = true, ClockFault::PllStop),
        (|model| model.hse_dead = true, ClockFault::Hse),
        (|model| model.pll_dead = true, ClockFault::Pll),
        (
            |model| model.pll_switch_stuck = true,
            ClockFault::SwitchToPll,
        ),
    ];
    for (inject, expected) in cases {
        let mut model = bootloader_with(inject);
        assert_eq!(
            configure_clocks(&mut model, ALL_CHECKS, PllSource::Hse),
            Err(expected)
        );
    }
}

/// HSERDY that does not clear stops the clearing of a bypass (SPH-CHIP-L4-009).
/// @relation(SPH-CHIP-L4-009, scope=function, role=Verifies)
#[test]
fn an_hse_that_does_not_stop_gives_its_fault() {
    let mut model = state_with(SW_HSI16, CR1_RESET, 0);
    let cr = model.get(RCC_CR) | CR_HSEON | CR_HSERDY | CR_HSEBYP;
    model.set(RCC_CR, cr);
    model.hse_stuck_on = true;
    assert_eq!(
        configure_clocks(&mut model, ALL_CHECKS, PllSource::Hse),
        Err(ClockFault::HseStop)
    );
}

/// Each fault of the clock setting maps to its step; the match has no wildcard, so a new fault fails
/// the build of the test until the test names it.
/// @relation(SPH-CHIP-L4-009, scope=function, role=Verifies)
#[test]
fn each_clock_fault_names_one_step() {
    let faults = [
        ClockFault::WaitStates,
        ClockFault::Voltage,
        ClockFault::Hsi16,
        ClockFault::SwitchToHsi16,
        ClockFault::PllStop,
        ClockFault::HseStop,
        ClockFault::Hse,
        ClockFault::Pll,
        ClockFault::SwitchToPll,
    ];
    let mut steps = Vec::new();
    for fault in faults {
        let step = match fault {
            ClockFault::WaitStates | ClockFault::Voltage => "supply",
            ClockFault::Hsi16 | ClockFault::SwitchToHsi16 | ClockFault::PllStop => "stop the PLL",
            ClockFault::HseStop | ClockFault::Hse => "start the HSE",
            ClockFault::Pll | ClockFault::SwitchToPll => "switch to the PLL",
        };
        steps.push(step);
    }
    assert_eq!(steps.len(), faults.len());
}

/// Without the two waits of the emulated machine, a flash interface that ignores the write and an
/// HSERDY that never sets give no fault, and SYSCLK still comes from the PLL (SPH-CHIP-L4-009,
/// SPH-CHIP-L4-012). With each wait, the same state gives the fault of the wait states.
/// @relation(SPH-CHIP-L4-009, SPH-CHIP-L4-012, scope=function, role=Verifies)
#[test]
fn the_emulated_checks_skip_only_the_two_waits() {
    let emulated = Checks {
        wait_states: false,
        hse_ready: false,
    };
    let mut model = Model::bootloader();
    model.set(FLASH_ACR, crate::tests::model::ACR_RESET);
    model.flash_ignores_writes = true;
    model.hse_dead = true;
    let mut checked = model.clone();
    assert_eq!(
        configure_clocks(&mut model, emulated, PllSource::Hse),
        Ok(())
    );
    assert_eq!(model.sysclk(), SW_PLL);
    assert_eq!(
        configure_clocks(&mut checked, ALL_CHECKS, PllSource::Hse),
        Err(ClockFault::WaitStates)
    );
}

/// The PLL takes the HSI16 with PLLM = 2, PLLN = 20 and PLLR = 2: the 8 MHz input of the crystal
/// setting, and so the same VCO and the same 80 MHz, inside each limit of DS11453, table 52
/// (SPH-CHIP-L4-036).
/// @relation(SPH-CHIP-L4-036, scope=function, role=Verifies)
#[test]
fn the_pll_gives_80_mhz_from_the_hsi16_inside_its_limits() {
    let cfgr = PLLCFGR_HSI16_VALUE;
    assert_eq!(field(cfgr, 0, 2), 0b10, "PLLSRC = HSI16");
    let m = field(cfgr, 4, 3) + 1;
    let n = field(cfgr, 8, 7);
    assert_eq!((m, n), (HSI16_PLL_M, PLL_N));
    assert_eq!(
        HSI16_HZ / m,
        HSE_HZ / PLL_M,
        "the PLL input of the crystal setting"
    );
    assert_eq!(pllclk_hz(HSI16_HZ, cfgr), SYSCLK_HZ);
    assert_eq!(field(cfgr, 24, 1), 1, "PLLREN: the PLLCLK output");
    assert_eq!(field(cfgr, 16, 1), 0, "PLLPEN clear");
    assert_eq!(field(cfgr, 20, 1), 0, "PLLQEN clear");
}

/// Each source gives its value of RCC_PLLCFGR. The two values differ only in PLLSRC and PLLM
/// (SPH-CHIP-L4-010, SPH-CHIP-L4-036).
/// @relation(SPH-CHIP-L4-010, SPH-CHIP-L4-036, scope=function, role=Verifies)
#[test]
fn each_pll_source_gives_its_setting() {
    assert_eq!(pllcfgr(PllSource::Hse), PLLCFGR_VALUE);
    assert_eq!(pllcfgr(PllSource::Hsi16), PLLCFGR_HSI16_VALUE);
    let differ = PLLCFGR_VALUE ^ PLLCFGR_HSI16_VALUE;
    assert_eq!(
        differ & !(0b11 | (0b111 << 4)),
        0,
        "only PLLSRC and PLLM differ"
    );
}

/// Gives a state that earlier code can leave on a board with no crystal: SYSCLK of 80 MHz from the
/// PLL on the HSI16.
fn pll_on_hsi16() -> Model {
    let mut model = state_with(SW_HSI16, CR1_RESET, FLASH_LATENCY);
    let cr = model.get(RCC_CR) | CR_PLLON | CR_PLLRDY;
    model.set(RCC_CR, cr);
    model.set(RCC_PLLCFGR, PLLCFGR_HSI16_VALUE);
    model.set(RCC_CFGR, SW_PLL | (SW_PLL << 2));
    model
}

/// With no crystal, from each state that earlier code can leave, the HSI16 source ends with SYSCLK
/// from the PLL on the HSI16, four wait states and range 1, breaks no rule, and never sets HSEON
/// (SPH-CHIP-L4-036, SPH-CHIP-L4-009, SPH-CHIP-L4-006).
/// @relation(SPH-CHIP-L4-036, SPH-CHIP-L4-009, SPH-CHIP-L4-006, scope=function, role=Verifies)
#[test]
fn with_no_crystal_the_hsi16_source_ends_at_80_mhz_and_leaves_the_hse_off() {
    for mut model in no_crystal_states() {
        model.hse_dead = true;
        assert_eq!(
            configure_clocks(&mut model, ALL_CHECKS, PllSource::Hsi16),
            Ok(())
        );
        assert_hsi16_tree(&model);
    }
}

/// Gives each state that earlier code can leave on a board with no crystal: SYSCLK from the MSI or
/// the HSI16 in range 1 or range 2 with no wait state, and from the PLL on the HSI16.
fn no_crystal_states() -> Vec<Model> {
    let mut states = vec![pll_on_hsi16()];
    for source in [SW_MSI, SW_HSI16] {
        for cr1 in [CR1_RESET, CR1_RANGE2] {
            states.push(state_with(source, cr1, 0));
        }
    }
    states
}

/// Checks the end state of the HSI16 source: no broken rule, SYSCLK from the PLL with the HSI16
/// setting, four wait states, range 1, and no write of HSEON.
fn assert_hsi16_tree(model: &Model) {
    assert_eq!(model.broken, []);
    assert_eq!(model.sysclk(), SW_PLL);
    assert_eq!(model.get(RCC_PLLCFGR), PLLCFGR_HSI16_VALUE);
    assert_eq!(model.get(FLASH_ACR) & ACR_LATENCY, FLASH_LATENCY);
    assert_eq!(model.get(PWR_CR1) & CR1_VOS, VOS_RANGE1);
    let cr = RCC_CR.address();
    let hse_started = model
        .writes
        .iter()
        .any(|&(address, value)| address == cr && value & CR_HSEON != 0);
    assert!(!hse_started, "HSEON written");
}

/// From the state of a bootloader on a crystal, the HSI16 source moves the PLL to the HSI16 with the
/// PLL stopped while its setting changes (SPH-CHIP-L4-036, SPH-CHIP-L4-006).
/// @relation(SPH-CHIP-L4-036, SPH-CHIP-L4-006, scope=function, role=Verifies)
#[test]
fn the_hsi16_source_moves_a_running_pll_from_the_hse() {
    let mut model = Model::bootloader();
    assert_eq!(
        configure_clocks(&mut model, ALL_CHECKS, PllSource::Hsi16),
        Ok(())
    );
    assert_eq!(model.broken, []);
    assert_eq!(model.sysclk(), SW_PLL);
    assert_eq!(model.get(RCC_PLLCFGR), PLLCFGR_HSI16_VALUE);
}

/// The PLL of each source starts only while its oscillator runs: the model records a start of the
/// PLL on an oscillator that is off (SPH-CHIP-L4-009).
/// @relation(SPH-CHIP-L4-009, SPH-CHIP-L4-036, scope=function, role=Verifies)
#[test]
fn the_model_refuses_a_pll_on_an_oscillator_that_is_off() {
    let mut model = state_with(SW_MSI, CR1_RESET, FLASH_LATENCY);
    model.set(RCC_PLLCFGR, PLLCFGR_VALUE);
    let cr = model.get(RCC_CR) | CR_PLLON;
    model.write(RCC_CR, cr);
    assert_eq!(model.broken, [Broken::PllSourceOff]);
}

/// With the HSI16 source, the steps that can fail are those of the supply, the stop of the PLL and
/// the switch to the PLL: a dead crystal gives no fault (SPH-CHIP-L4-036, SPH-CHIP-L4-009).
/// @relation(SPH-CHIP-L4-036, SPH-CHIP-L4-009, scope=function, role=Verifies)
#[test]
fn each_step_of_the_hsi16_source_that_does_not_complete_gives_its_fault() {
    type Inject = fn(&mut Model);
    let cases: [(Inject, ClockFault); 6] = [
        (|model| model.vosf_stuck = true, ClockFault::Voltage),
        (|model| model.hsi_dead = true, ClockFault::Hsi16),
        (
            |model| model.hsi_switch_stuck = true,
            ClockFault::SwitchToHsi16,
        ),
        (|model| model.pll_stuck_on = true, ClockFault::PllStop),
        (|model| model.pll_dead = true, ClockFault::Pll),
        (
            |model| model.pll_switch_stuck = true,
            ClockFault::SwitchToPll,
        ),
    ];
    for (inject, expected) in cases {
        let mut model = pll_on_hsi16();
        model.hse_dead = true;
        inject(&mut model);
        assert_eq!(
            configure_clocks(&mut model, ALL_CHECKS, PllSource::Hsi16),
            Err(expected)
        );
    }
}
