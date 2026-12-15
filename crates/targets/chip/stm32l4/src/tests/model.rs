// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A model of the registers of the clock tree, the power control, the flash interface and the reset
//! flags, for the host tests. It obeys the rules of RM0394 that the start sequence depends on, and
//! records each write that breaks one, so that a test sees a sequence that the chip would refuse.

use crate::bus::Bus;
use crate::clocks::{
    ACR_LATENCY, CFGR_SW, CFGR_SWS, CR_HSEBYP, CR_HSEON, CR_HSERDY, CR_HSION, CR_HSIRDY, CR_PLLON,
    CR_PLLRDY, CR_PLLSAI1ON, CR_PLLSAI1RDY, CR1_VOS, FLASH_LATENCY, SR2_VOSF, SW_HSI16, SW_PLL,
    VOS_RANGE1,
};
use crate::registers::{
    FLASH_ACR, PWR_CR1, PWR_SR2, RCC_APB1ENR1, RCC_CFGR, RCC_CR, RCC_CSR, RCC_PLLCFGR,
};
use hs_sophron_register::Register;
use std::collections::BTreeMap;

/// RCC_CR.MSION, bit 0, and MSIRDY, bit 1.
const CR_MSION_MSIRDY: u32 = 0b11;
/// RCC_CR.MSIRDY, bit 1.
const CR_MSIRDY: u32 = 0b10;
/// SW and SWS value of the MSI (RM0394, section 6.4.3).
pub const SW_MSI: u32 = 0b00;
/// SW and SWS value of the HSE.
pub const SW_HSE: u32 = 0b10;

/// A rule of RM0394 that a write broke.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Broken {
    /// RCC_PLLCFGR written while the PLL or the PLLSAI1 runs (RM0394, sections 6.2.5 and 6.4.4).
    PllConfigWhileOn,
    /// PLLON cleared while the PLL is SYSCLK (RM0394, section 6.4.1).
    PllOffWhileSysclk,
    /// HSEBYP changed while the HSE runs (RM0394, section 6.4.1).
    BypassWhileHseOn,
    /// HSEON cleared while the HSE feeds SYSCLK (RM0394, section 6.4.1).
    HseOffWhileSysclk,
    /// SYSCLK switched to the PLL with fewer than four wait states (RM0394, section 3.3.3).
    PllWithoutWaitStates,
    /// SYSCLK switched to the PLL outside range 1 (RM0394, section 5.1.7).
    PllOutsideRange1,
    /// PLLON set while the oscillator that RCC_PLLCFGR.PLLSRC selects is off (RM0394, section
    /// 6.2.5).
    PllSourceOff,
}

/// The registers, and the faults that a test injects.
#[derive(Clone, Debug, Default)]
pub struct Model {
    /// The value of each register that the model holds, by address.
    pub values: BTreeMap<usize, u32>,
    /// Each broken rule, in the order of the writes.
    pub broken: Vec<Broken>,
    /// Each write, as the address and the value written.
    pub writes: Vec<(usize, u32)>,
    /// FLASH_ACR ignores a write, as an emulator that does not model it.
    pub flash_ignores_writes: bool,
    /// VOSF stays set.
    pub vosf_stuck: bool,
    /// HSIRDY never sets.
    pub hsi_dead: bool,
    /// SWS never reports the HSI16.
    pub hsi_switch_stuck: bool,
    /// PLLRDY never clears.
    pub pll_stuck_on: bool,
    /// HSERDY never clears.
    pub hse_stuck_on: bool,
    /// HSERDY never sets: no crystal.
    pub hse_dead: bool,
    /// PLLRDY never sets.
    pub pll_dead: bool,
    /// SWS never reports the PLL.
    pub pll_switch_stuck: bool,
}

/// The reset value of RCC_PLLCFGR (RM0394, section 6.4.4).
pub const PLLCFGR_RESET: u32 = 0x0000_1000;
/// The reset value of FLASH_ACR (RM0394, section 3.7.1).
pub const ACR_RESET: u32 = 0x0000_0600;
/// The reset value of PWR_CR1: range 1 (RM0394, section 5.4.1).
pub const CR1_RESET: u32 = 0x0000_0200;
/// PWR_CR1 in range 2.
pub const CR1_RANGE2: u32 = 0x0000_0400;

impl Model {
    /// The registers after a power-on reset: SYSCLK from the MSI at 4 MHz, no wait state, range 1,
    /// and the flags of a pin reset and a brown-out (RM0394, sections 6.4.1, 6.4.29, 3.7.1, 5.4.1).
    pub fn after_reset() -> Model {
        let mut model = Model::default();
        model.set(RCC_CR, 0x0000_0063);
        model.set(RCC_CFGR, 0);
        model.set(RCC_PLLCFGR, PLLCFGR_RESET);
        model.set(RCC_CSR, 0x0C00_0600);
        model.set(FLASH_ACR, ACR_RESET);
        model.set(PWR_CR1, CR1_RESET);
        model
    }

    /// The registers that the bootloader leaves at its jump: SYSCLK of 80 MHz from the PLL on the
    /// HSE with PLLM 3, PLLN 20 and PLLR 2, four wait states, range 1, the MSI still on, and the
    /// flag of a watchdog reset.
    pub fn bootloader() -> Model {
        let mut model = Model::after_reset();
        let cr = CR_MSION_MSIRDY | CR_HSEON | CR_HSERDY | CR_PLLON | CR_PLLRDY;
        model.set(RCC_CR, cr);
        model.set(RCC_CFGR, SW_PLL | (SW_PLL << 2));
        model.set(RCC_PLLCFGR, crate::clocks::PLLCFGR_VALUE);
        model.set(FLASH_ACR, ACR_RESET | FLASH_LATENCY);
        model.set(RCC_CSR, 0x2400_0600);
        model
    }

    /// Sets a register with no rule check.
    pub fn set(&mut self, register: Register<u32>, value: u32) {
        self.values.insert(register.address(), value);
    }

    /// Gives the value of a register; 0 for a register that the model does not hold.
    pub fn get(&self, register: Register<u32>) -> u32 {
        self.values.get(&register.address()).copied().unwrap_or(0)
    }

    /// The SYSCLK source that SWS reports.
    pub fn sysclk(&self) -> u32 {
        (self.get(RCC_CFGR) & CFGR_SWS) >> 2
    }

    /// Tells whether a SYSCLK source is ready, so that a switch to it completes.
    fn ready(&self, source: u32) -> bool {
        let cr = self.get(RCC_CR);
        let ready = [CR_MSIRDY, CR_HSIRDY, CR_HSERDY, CR_PLLRDY];
        let index = usize::try_from(source).unwrap_or(0);
        cr & ready[index] != 0
    }

    /// Tells whether the oscillator that RCC_PLLCFGR.PLLSRC selects is on in `cr`: 01 the MSI, 10
    /// the HSI16, 11 the HSE, and 00 no clock (RM0394, section 6.4.4).
    fn pll_source_on(&self, cr: u32) -> bool {
        let enable = match self.get(RCC_PLLCFGR) & 0b11 {
            0b01 => 1,
            0b10 => CR_HSION,
            0b11 => CR_HSEON,
            _ => 0,
        };
        cr & enable != 0
    }

    fn write_cr(&mut self, value: u32) {
        let old = self.get(RCC_CR);
        let sysclk = self.sysclk();
        let mut new = value;
        if old & CR_PLLON != 0 && new & CR_PLLON == 0 && sysclk == SW_PLL {
            self.broken.push(Broken::PllOffWhileSysclk);
            new |= CR_PLLON;
        }
        if old & CR_PLLON == 0 && new & CR_PLLON != 0 && !self.pll_source_on(new) {
            self.broken.push(Broken::PllSourceOff);
        }
        let pll_on_hse = old & CR_PLLON != 0 && self.get(RCC_PLLCFGR) & 0b11 == 0b11;
        let hse_feeds = sysclk == SW_HSE || (sysclk == SW_PLL && pll_on_hse);
        if old & CR_HSEON != 0 && new & CR_HSEON == 0 && hse_feeds {
            self.broken.push(Broken::HseOffWhileSysclk);
            new |= CR_HSEON;
        }
        if (old ^ new) & CR_HSEBYP != 0 && old & CR_HSERDY != 0 {
            self.broken.push(Broken::BypassWhileHseOn);
            new = (new & !CR_HSEBYP) | (old & CR_HSEBYP);
        }
        new = self.ready_flags(new);
        self.set(RCC_CR, new);
    }

    /// Gives RCC_CR with each ready flag that follows its enable bit, unless a fault holds it.
    fn ready_flags(&self, cr: u32) -> u32 {
        let mut new = cr & !(CR_HSIRDY | CR_HSERDY | CR_PLLRDY | CR_PLLSAI1RDY);
        let hsi_on = cr & CR_HSION != 0 || self.sysclk() == SW_HSI16;
        if hsi_on && !self.hsi_dead {
            new |= CR_HSION | CR_HSIRDY;
        }
        let hse_ready = (cr & CR_HSEON != 0 && !self.hse_dead) || self.hse_stuck_on;
        if hse_ready {
            new |= CR_HSERDY;
        }
        let pll_ready = (cr & CR_PLLON != 0 && !self.pll_dead) || self.pll_stuck_on;
        if pll_ready {
            new |= CR_PLLRDY;
        }
        if cr & CR_PLLSAI1ON != 0 {
            new |= CR_PLLSAI1RDY;
        }
        new
    }

    fn write_cfgr(&mut self, value: u32) {
        let target = value & CFGR_SW;
        let mut sws = self.sysclk();
        let stuck = (target == SW_HSI16 && self.hsi_switch_stuck)
            || (target == SW_PLL && self.pll_switch_stuck);
        if self.ready(target) && !stuck {
            sws = target;
        }
        if sws == SW_PLL && self.sysclk() != SW_PLL {
            self.check_pll_switch();
        }
        self.set(RCC_CFGR, (value & !CFGR_SWS) | (sws << 2));
    }

    fn check_pll_switch(&mut self) {
        if self.get(FLASH_ACR) & ACR_LATENCY < FLASH_LATENCY {
            self.broken.push(Broken::PllWithoutWaitStates);
        }
        if self.get(PWR_CR1) & CR1_VOS != VOS_RANGE1 {
            self.broken.push(Broken::PllOutsideRange1);
        }
    }

    fn write_pllcfgr(&mut self, value: u32) {
        if self.get(RCC_CR) & (CR_PLLON | CR_PLLSAI1ON) != 0 {
            self.broken.push(Broken::PllConfigWhileOn);
            return;
        }
        self.set(RCC_PLLCFGR, value);
    }

    fn write_sr2_view(&mut self) {
        let vosf = if self.vosf_stuck { SR2_VOSF } else { 0 };
        self.set(PWR_SR2, vosf);
    }
}

impl Bus for Model {
    fn read(&mut self, register: Register<u32>) -> u32 {
        if register == PWR_SR2 {
            self.write_sr2_view();
        }
        self.get(register)
    }

    fn write(&mut self, register: Register<u32>, value: u32) {
        self.writes.push((register.address(), value));
        if register == RCC_CR {
            self.write_cr(value);
            return;
        }
        if register == RCC_CFGR {
            self.write_cfgr(value);
            return;
        }
        if register == RCC_PLLCFGR {
            self.write_pllcfgr(value);
            return;
        }
        if register == FLASH_ACR && self.flash_ignores_writes {
            return;
        }
        if register == RCC_CSR {
            let flags = if value & crate::reset_flags::CSR_RMVF != 0 {
                0
            } else {
                self.get(RCC_CSR) & crate::reset_flags::CSR_FLAGS
            };
            let kept = value & !(crate::reset_flags::CSR_FLAGS | crate::reset_flags::CSR_RMVF);
            self.set(RCC_CSR, flags | kept);
            return;
        }
        self.set(register, value);
    }
}

/// The SYSCLK sources, for a test that names one.
pub const SOURCES: [u32; 4] = [SW_MSI, SW_HSI16, SW_HSE, SW_PLL];

/// Gives the model of a state with SYSCLK from `source`, the voltage range of `cr1`, and the wait
/// states of `latency`. The source runs and is ready.
pub fn state_with(source: u32, cr1: u32, latency: u32) -> Model {
    let mut model = Model::after_reset();
    let mut cr = CR_MSION_MSIRDY;
    let enables = [0, CR_HSION | CR_HSIRDY, CR_HSEON | CR_HSERDY, 0];
    cr |= enables[usize::try_from(source).unwrap_or(0)];
    if source == SW_PLL {
        cr |= CR_HSEON | CR_HSERDY | CR_PLLON | CR_PLLRDY;
        model.set(RCC_PLLCFGR, crate::clocks::PLLCFGR_VALUE);
    }
    model.set(RCC_CR, cr);
    model.set(RCC_CFGR, source | (source << 2));
    model.set(PWR_CR1, cr1);
    model.set(FLASH_ACR, ACR_RESET | latency);
    model.set(RCC_APB1ENR1, 0);
    model
}
