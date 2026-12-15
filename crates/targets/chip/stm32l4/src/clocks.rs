// @relation(SPH-CHIP-L4-009, SPH-CHIP-L4-006, SPH-CHIP-L4-011, SPH-CHIP-L4-012, SPH-CHIP-L4-010, SPH-CHIP-L4-036, SPH-CHIP-L4-037, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The clock tree of the chip layer: SYSCLK of 80 MHz from the PLL, in voltage range 1 with four flash
//! wait states (SPH-CHIP-L4-009). The PLL runs on the 24 MHz crystal of the HSE (SPH-CHIP-L4-010), or
//! on the HSI16 for a board that states no oscillator (SPH-CHIP-L4-036). The sequence starts from each state
//! that earlier code can leave, the state that a bootloader leaves included: SYSCLK from the PLL, which cannot take a
//! new configuration while it runs (SPH-CHIP-L4-006). Each value and bit is from RM0394 Rev 5.

use crate::bus::{Bus, wait_for};
use crate::registers::{FLASH_ACR, PWR_CR1, PWR_SR2, RCC_APB1ENR1, RCC_CFGR, RCC_CR, RCC_PLLCFGR};

/// The frequency of the crystal of the HSE that the chip layer serves (SPH-CHIP-L4-010).
pub const HSE_HZ: u32 = 24_000_000;
/// The divider PLLM: 24 MHz / 3 = 8 MHz, inside the PLL input range of 4 to 16 MHz (DS11453, table
/// 52).
pub const PLL_M: u32 = 3;
/// The multiplier PLLN: 8 MHz × 20 = 160 MHz, inside the VCO range of 96 to 344 MHz in range 1
/// (DS11453, table 52).
pub const PLL_N: u32 = 20;
/// The frequency of the HSI16 (RM0394, section 6.2.2).
pub const HSI16_HZ: u32 = 16_000_000;
/// The divider PLLM for the HSI16: 16 MHz / 2 = 8 MHz, the PLL input of the crystal setting
/// (SPH-CHIP-L4-036).
pub const HSI16_PLL_M: u32 = 2;
/// The divider PLLR: 160 MHz / 2 = 80 MHz.
pub const PLL_R: u32 = 2;
/// SYSCLK, HCLK, PCLK1 and PCLK2: each prescaler divides by 1.
pub const SYSCLK_HZ: u32 = 80_000_000;
/// The clock of TIM2: PCLK1, because the APB1 prescaler is 1 (RM0394, section 6.2.14).
pub const TIMER_HZ: u32 = SYSCLK_HZ;
/// The prescaler of TIM2, minus one: 80 MHz / 80 = 1 MHz (RM0394, section 27.4.14; SPH-CHIP-L4-016).
pub const TIMER_PRESCALER: u32 = 79;
/// Four flash wait states: HCLK up to 80 MHz in range 1 (RM0394, section 3.3.3, table 9).
pub const FLASH_LATENCY: u32 = 4;

/// The reads of a status register before a wait gives up, for each wait but the start of the HSE.
/// Each read takes at least one cycle of a processor clock of at most 80 MHz, so the bound is at
/// least 5 ms. The PLL locks in at most 40 µs (DS11453, table 52).
pub const READY_POLLS: u32 = 400_000;
/// The reads of RCC_CR before the wait for HSERDY gives up. The wait runs on the HSI16, at most
/// 16.24 MHz (16 MHz + 1.5 %, DS11453, table 48), and each read takes at least one cycle, so the
/// bound is at least 104 ms (SPH-CHIP-L4-009).
pub const HSE_POLLS: u32 = 1_700_000;

/// RCC_CR.HSION, bit 8 (RM0394, section 6.4.1).
pub const CR_HSION: u32 = 1 << 8;
/// RCC_CR.HSIRDY, bit 10.
pub const CR_HSIRDY: u32 = 1 << 10;
/// RCC_CR.HSEON, bit 16.
pub const CR_HSEON: u32 = 1 << 16;
/// RCC_CR.HSERDY, bit 17.
pub const CR_HSERDY: u32 = 1 << 17;
/// RCC_CR.HSEBYP, bit 18: "can be written only if the HSE oscillator is disabled".
pub const CR_HSEBYP: u32 = 1 << 18;
/// RCC_CR.PLLON, bit 24: "cannot be reset if the PLL clock is used as the system clock".
pub const CR_PLLON: u32 = 1 << 24;
/// RCC_CR.PLLRDY, bit 25.
pub const CR_PLLRDY: u32 = 1 << 25;
/// RCC_CR.PLLSAI1ON, bit 26. PLLM and PLLSRC take a write only while it is clear too.
pub const CR_PLLSAI1ON: u32 = 1 << 26;
/// RCC_CR.PLLSAI1RDY, bit 27.
pub const CR_PLLSAI1RDY: u32 = 1 << 27;

/// RCC_CFGR.SW, bits 1:0 (RM0394, section 6.4.3).
pub const CFGR_SW: u32 = 0b11;
/// RCC_CFGR.SWS, bits 3:2.
pub const CFGR_SWS: u32 = 0b11 << 2;
/// RCC_CFGR.HPRE, bits 7:4; 0 does not divide.
pub const CFGR_HPRE: u32 = 0b1111 << 4;
/// RCC_CFGR.PPRE1, bits 10:8; 0 does not divide.
pub const CFGR_PPRE1: u32 = 0b111 << 8;
/// RCC_CFGR.PPRE2, bits 13:11; 0 does not divide.
pub const CFGR_PPRE2: u32 = 0b111 << 11;
/// SW = HSI16.
pub const SW_HSI16: u32 = 0b01;
/// SWS = HSI16.
pub const SWS_HSI16: u32 = 0b01 << 2;
/// SW = PLL.
pub const SW_PLL: u32 = 0b11;
/// SWS = PLL.
pub const SWS_PLL: u32 = 0b11 << 2;

/// RCC_PLLCFGR.PLLSRC = HSE, bits 1:0 (RM0394, section 6.4.4).
pub const PLLSRC_HSE: u32 = 0b11;
/// RCC_PLLCFGR.PLLSRC = HSI16.
pub const PLLSRC_HSI16: u32 = 0b10;
/// RCC_PLLCFGR.PLLM, bits 6:4: the field holds PLLM - 1, so 0b010 divides by 3.
pub const PLLM_DIV3: u32 = 0b010 << 4;
/// RCC_PLLCFGR.PLLM = 0b001: divides by 2.
pub const PLLM_DIV2: u32 = 0b001 << 4;
/// RCC_PLLCFGR.PLLN, bits 14:8, at 20.
pub const PLLN_20: u32 = 20 << 8;
/// RCC_PLLCFGR.PLLREN, bit 24: the PLLCLK output, which feeds SYSCLK.
pub const PLLCFGR_PLLREN: u32 = 1 << 24;
/// RCC_PLLCFGR.PLLR, bits 26:25: 0b00 divides by 2.
pub const PLLR_DIV2: u32 = 0b00 << 25;
/// The value of RCC_PLLCFGR: the HSE through PLLM = 3, PLLN = 20 and PLLR = 2, with only the
/// PLLCLK output enabled (SPH-CHIP-L4-010).
pub const PLLCFGR_VALUE: u32 = PLLSRC_HSE | PLLM_DIV3 | PLLN_20 | PLLCFGR_PLLREN | PLLR_DIV2;
/// The value of RCC_PLLCFGR for a board with no oscillator: the HSI16 through PLLM = 2, PLLN = 20 and
/// PLLR = 2, with only the PLLCLK output enabled (SPH-CHIP-L4-036).
pub const PLLCFGR_HSI16_VALUE: u32 =
    PLLSRC_HSI16 | PLLM_DIV2 | PLLN_20 | PLLCFGR_PLLREN | PLLR_DIV2;

/// The input of the PLL, which the oscillator of the board selects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PllSource {
    /// The 24 MHz crystal of the HSE (SPH-CHIP-L4-010).
    Hse,
    /// The HSI16, for a board that states no oscillator (SPH-CHIP-L4-036).
    Hsi16,
}

/// Gives the value of RCC_PLLCFGR for `source` (SPH-CHIP-L4-010, SPH-CHIP-L4-036).
pub const fn pllcfgr(source: PllSource) -> u32 {
    match source {
        PllSource::Hse => PLLCFGR_VALUE,
        PllSource::Hsi16 => PLLCFGR_HSI16_VALUE,
    }
}

/// RCC_APB1ENR1.PWREN, bit 28 (RM0394, section 6.4.18).
pub const APB1ENR1_PWREN: u32 = 1 << 28;
/// PWR_CR1.VOS, bits 10:9 (RM0394, section 5.4.1).
pub const CR1_VOS: u32 = 0b11 << 9;
/// PWR_CR1.VOS = 01: range 1.
pub const VOS_RANGE1: u32 = 0b01 << 9;
/// PWR_SR2.VOSF, bit 10 (RM0394, section 5.4.6).
pub const SR2_VOSF: u32 = 1 << 10;
/// FLASH_ACR.LATENCY, bits 2:0 (RM0394, section 3.7.1).
pub const ACR_LATENCY: u32 = 0b111;
/// FLASH_ACR.PRFTEN, bit 8: the prefetch of the flash interface (RM0394, section 3.7.1).
pub const ACR_PRFTEN: u32 = 1 << 8;

/// The step of the clock setting that did not complete within its bound. The caller commands the
/// safe state on each (SPH-CHIP-L4-009).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockFault {
    /// FLASH_ACR did not read back four wait states (SPH-CHIP-L4-012).
    WaitStates,
    /// PWR_SR2.VOSF did not clear after the selection of range 1 (SPH-CHIP-L4-011).
    Voltage,
    /// HSIRDY did not set.
    Hsi16,
    /// SWS did not report the HSI16.
    SwitchToHsi16,
    /// PLLRDY or PLLSAI1RDY did not clear.
    PllStop,
    /// HSERDY did not clear before the bypass could be cleared.
    HseStop,
    /// HSERDY did not set within the bound of SPH-CHIP-L4-009.
    Hse,
    /// PLLRDY did not set.
    Pll,
    /// SWS did not report the PLL.
    SwitchToPll,
}

/// The waits of the clock setting that a kernel image runs. The kernel image of the STM32L431 runs
/// each; the kernel image of the emulated machine skips the two that the emulator cannot satisfy
/// (SPH-CHIP-L4-009, SPH-CHIP-L4-012).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checks {
    /// Read FLASH_ACR back until it holds four wait states (SPH-CHIP-L4-012).
    pub wait_states: bool,
    /// Wait for HSERDY after HSEON (SPH-CHIP-L4-009).
    pub hse_ready: bool,
}

/// Each wait of the clock setting: the checks of the STM32L431.
pub const ALL_CHECKS: Checks = Checks {
    wait_states: true,
    hse_ready: true,
};

/// Gives the value of FLASH_ACR with four wait states and the prefetch on, and each other bit of
/// `acr` kept: the caches keep their state (SPH-CHIP-L4-012, SPH-CHIP-L4-037). With the prefetch on,
/// ES0318 erratum 2.2.16 cannot execute an unreachable instruction after a wake-up from WFI while a
/// debugger sets DBG_SLEEP or DBG_STOP.
pub const fn flash_acr(acr: u32) -> u32 {
    (acr & !ACR_LATENCY) | FLASH_LATENCY | ACR_PRFTEN
}

/// Sets the clock tree of SPH-CHIP-L4-009 from each state that earlier code can leave (SPH-CHIP-L4-006):
///
/// 1. four wait states with the prefetch on, read back (SPH-CHIP-L4-012, SPH-CHIP-L4-037);
/// 2. range 1, with the wait for VOSF (SPH-CHIP-L4-011);
/// 3. SYSCLK from the HSI16, so that the PLL can stop;
/// 4. the PLL and the PLLSAI1 stopped, so that RCC_PLLCFGR takes a write (RM0394, section 6.2.5);
/// 5. for the HSE source only, the HSE in crystal mode, with the wait for HSERDY; the HSI16 source
///    does not start the HSE (SPH-CHIP-L4-036);
/// 6. the PLL set for `source` and started, the prescalers at 1, and SYSCLK from the PLL.
///
/// Gives the step that did not complete; the registers then hold the state of that step. `checks`
/// selects the waits of the kernel image.
pub fn configure_clocks<B: Bus>(
    bus: &mut B,
    checks: Checks,
    source: PllSource,
) -> Result<(), ClockFault> {
    let supply = raise_supply(bus, checks);
    let Ok(()) = supply else {
        return supply;
    };
    let stopped = stop_pll(bus);
    let Ok(()) = stopped else {
        return stopped;
    };
    if let PllSource::Hse = source {
        let started = start_hse(bus, checks);
        let Ok(()) = started else {
            return started;
        };
    }
    switch_to_pll(bus, source)
}

/// Sets four wait states and range 1, each with its wait.
fn raise_supply<B: Bus>(bus: &mut B, checks: Checks) -> Result<(), ClockFault> {
    let acr = bus.read(FLASH_ACR);
    bus.write(FLASH_ACR, flash_acr(acr));
    let confirmed = wait_for(bus, FLASH_ACR, ACR_LATENCY, FLASH_LATENCY, READY_POLLS);
    if checks.wait_states && !confirmed {
        return Err(ClockFault::WaitStates);
    }
    // Earlier code can leave the clocks of the APB peripherals off; PWR needs its clock.
    bus.modify(RCC_APB1ENR1, 0, APB1ENR1_PWREN);
    let _ = bus.read(RCC_APB1ENR1);
    bus.modify(PWR_CR1, CR1_VOS, VOS_RANGE1);
    if !wait_for(bus, PWR_SR2, SR2_VOSF, 0, READY_POLLS) {
        return Err(ClockFault::Voltage);
    }
    Ok(())
}

/// Runs SYSCLK from the HSI16, and stops the PLL and the PLLSAI1.
fn stop_pll<B: Bus>(bus: &mut B) -> Result<(), ClockFault> {
    bus.modify(RCC_CR, 0, CR_HSION);
    if !wait_for(bus, RCC_CR, CR_HSIRDY, CR_HSIRDY, READY_POLLS) {
        return Err(ClockFault::Hsi16);
    }
    bus.modify(RCC_CFGR, CFGR_SW, SW_HSI16);
    if !wait_for(bus, RCC_CFGR, CFGR_SWS, SWS_HSI16, READY_POLLS) {
        return Err(ClockFault::SwitchToHsi16);
    }
    bus.modify(RCC_CR, CR_PLLON | CR_PLLSAI1ON, 0);
    let stopped = CR_PLLRDY | CR_PLLSAI1RDY;
    if !wait_for(bus, RCC_CR, stopped, 0, READY_POLLS) {
        return Err(ClockFault::PllStop);
    }
    Ok(())
}

/// Starts the HSE in crystal mode. A bypass that earlier code set is cleared first, with the HSE
/// stopped, because HSEBYP takes a write only then. Gives `HseStop` when the HSE does not stop, and
/// `Hse` when HSERDY does not set within [`HSE_POLLS`] reads.
fn start_hse<B: Bus>(bus: &mut B, checks: Checks) -> Result<(), ClockFault> {
    let bypassed = bus.read(RCC_CR) & CR_HSEBYP != 0;
    if bypassed {
        bus.modify(RCC_CR, CR_HSEON, 0);
        if !wait_for(bus, RCC_CR, CR_HSERDY, 0, READY_POLLS) {
            return Err(ClockFault::HseStop);
        }
        bus.modify(RCC_CR, CR_HSEBYP, 0);
    }
    bus.modify(RCC_CR, 0, CR_HSEON);
    if !checks.hse_ready {
        return Ok(());
    }
    if !wait_for(bus, RCC_CR, CR_HSERDY, CR_HSERDY, HSE_POLLS) {
        return Err(ClockFault::Hse);
    }
    Ok(())
}

/// Writes the PLL setting of `source`, starts the PLL, sets each prescaler to 1, and runs SYSCLK from
/// the PLL.
fn switch_to_pll<B: Bus>(bus: &mut B, source: PllSource) -> Result<(), ClockFault> {
    bus.write(RCC_PLLCFGR, pllcfgr(source));
    bus.modify(RCC_CR, 0, CR_PLLON);
    if !wait_for(bus, RCC_CR, CR_PLLRDY, CR_PLLRDY, READY_POLLS) {
        return Err(ClockFault::Pll);
    }
    bus.modify(RCC_CFGR, CFGR_HPRE | CFGR_PPRE1 | CFGR_PPRE2, 0);
    bus.modify(RCC_CFGR, CFGR_SW, SW_PLL);
    if !wait_for(bus, RCC_CFGR, CFGR_SWS, SWS_PLL, READY_POLLS) {
        return Err(ClockFault::SwitchToPll);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
