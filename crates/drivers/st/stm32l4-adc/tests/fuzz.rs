// @relation(SPH-DRV-STM32L4-061, SPH-DRV-STM32L4-064, SPH-DRV-STM32L4-071, SPH-DRV-STM32L4-073, SPH-DRV-STM32L4-075, SPH-DRV-STM32L4-076, SPH-DRV-STM32L4-077, SPH-DRV-STM32L4-078, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The driver against registers that read random values: no panic, and no write that the manual
//! forbids.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division,
    missing_docs,
    reason = "test code; the model of the ADC follows RM0394, chapter 16"
)]

mod model;

use std::cell::RefCell;
use std::rc::Rc;

use hs_sophron_stm32l4_adc::regs::{
    CCR, CFGR, CFGR2, CR, CR_ADCAL, CR_ADEN, CR_ADSTART, DIFSEL, IER, ISR, SMPR1, SMPR2, SQR1,
};
use hs_sophron_stm32l4_adc::{Adc, Clock, Config, Error, Registers};
use model::{Model, driver};

/// A xorshift generator with a fixed seed, so that a failure repeats.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn word(&mut self) -> u32 {
        self.next() as u32
    }

    fn below(&mut self, limit: u64) -> u64 {
        self.next() % limit
    }
}

type Shared = Rc<RefCell<Rng>>;

/// Registers whose each read gives a random value. Each read of ADC_CR gives a value with the bit
/// pattern of a random state, and each write is recorded.
struct Noise {
    rng: Shared,
    writes: Rc<RefCell<Vec<(u32, u32)>>>,
    bias: u64,
}

impl Registers for Noise {
    fn read(&mut self, _offset: u32) -> u32 {
        let mut rng = self.rng.borrow_mut();
        let word = rng.word();
        if rng.below(self.bias) == 0 {
            return word;
        }
        match rng.below(4) {
            0 => 0,
            1 => u32::MAX,
            2 => word & 0x0000_0FFF,
            _ => word | 0x0000_001D,
        }
    }

    fn write(&mut self, offset: u32, value: u32) {
        self.writes.borrow_mut().push((offset, value));
    }
}

/// A clock that advances by a random step, at least 1 µs, so that each wait ends.
struct Steps {
    rng: Shared,
    now: u64,
}

impl Clock for Steps {
    fn now_us(&mut self) -> u64 {
        self.now += 1 + self.rng.borrow_mut().below(3000);
        self.now
    }
}

/// Random configurations, and random register values in the power-up and the run, end with no panic
/// and with no write to an offset that the driver does not hold. A run starts only from an ADC_CR
/// that reads as enabled and idle, which random values rarely give, so this test covers the refusal
/// paths. `survives_random_faults_in_the_model` covers the runs that complete.
///
/// @relation(SPH-DRV-STM32L4-061, SPH-DRV-STM32L4-071, SPH-DRV-STM32L4-073, SPH-DRV-STM32L4-075, SPH-DRV-STM32L4-076, SPH-DRV-STM32L4-077, SPH-DRV-STM32L4-078, scope=function, role=Verifies)
#[test]
fn survives_random_register_values() {
    let rng: Shared = Rc::new(RefCell::new(Rng(0x9E37_79B9_7F4A_7C15)));
    let allowed = [CR, ISR, CCR, DIFSEL, CFGR, CFGR2, IER, SMPR1, SMPR2, SQR1];
    let mut powered = 0;
    for round in 0..4000 {
        let config = random_config(&mut rng.borrow_mut());
        let writes = Rc::new(RefCell::new(Vec::new()));
        let registers = Noise {
            rng: rng.clone(),
            writes: writes.clone(),
            bias: 2 + round % 7,
        };
        let clock = Steps {
            rng: rng.clone(),
            now: 0,
        };
        let Ok(mut adc) = Adc::new(registers, clock, config) else {
            assert!(writes.borrow().is_empty(), "a refused configuration writes");
            continue;
        };
        powered += usize::from(adc.power_up().is_ok());
        count_good_runs(&mut adc, 5);
        for (offset, _) in writes.borrow().iter() {
            assert!(allowed.contains(offset), "write to 0x{offset:03X}");
        }
    }
    assert!(powered > 5, "{powered} power-ups worked");
}

/// A configuration with a calibration value and channels that are often out of range.
fn random_config(rng: &mut Rng) -> Config {
    Config {
        vrefint_cal: (rng.word() >> rng.below(20)) as u16,
        first_channel: rng.below(24) as u8,
        second_channel: rng.below(24) as u8,
    }
}

/// Runs `attempts` times. Each count of a run that succeeds is at most 4095.
fn count_good_runs<R: Registers, C: Clock>(adc: &mut Adc<R, C>, attempts: usize) {
    for _ in 0..attempts {
        if let Ok(run) = adc.run() {
            assert!(run.vrefint <= 4095 && run.first <= 4095 && run.second <= 4095);
        }
    }
}

/// Random faults in the register model: a stalled calibration, ADRDY, conversion or ADSTART, an
/// overrun in a random conversion, a random ADC_DR value, bits of ADC_CR that another owner holds,
/// a random AHB clock and a random access time. The model panics on each access that the manual
/// forbids, so a pass shows that no fault leads the driver to one. A run that succeeds gives counts
/// of at most 4095, and a driver that reports a failure that is not an overrun, a result error or a
/// busy ADC is not ready.
///
/// @relation(SPH-DRV-STM32L4-064, SPH-DRV-STM32L4-071, SPH-DRV-STM32L4-075, SPH-DRV-STM32L4-078, scope=function, role=Verifies)
#[test]
fn survives_random_faults_in_the_model() {
    let mut rng = Rng(0xA076_1D64_78BD_642F);
    let mut good = 0;
    let mut failed = 0;
    for _ in 0..3000 {
        let mut model = Model::new();
        model.tick_us = 1 + rng.below(50);
        model.hclk_hz = 560_000 + rng.below(80_000_000 - 560_000);
        model.vdda_mv = 1700 + rng.below(1900) as u32;
        model.stall_calibration = rng.below(40) == 0;
        model.stall_ready = rng.below(40) == 0;
        model.stall_conversion = rng.below(20) == 0;
        model.stall_adstart = rng.below(20) == 0;
        model.overrun_at = (rng.below(3) == 0).then(|| rng.below(12) as usize);
        model.dr_override = (rng.below(6) == 0).then(|| rng.word());
        model.forced_cr = if rng.below(30) == 0 {
            rng.word() & 0x3F
        } else {
            0
        };
        let (mut adc, _shared) = driver(model);
        let _ = adc.power_up();
        for _ in 0..4 {
            match adc.run() {
                Ok(run) => {
                    good += 1;
                    assert!(run.vrefint <= 4095 && run.first <= 4095 && run.second <= 4095);
                }
                Err(Error::Timeout(_) | Error::NotReady) => {
                    failed += 1;
                    assert!(!adc.is_ready());
                }
                Err(_) => failed += 1,
            }
        }
    }
    assert!(good > 1000, "{good} runs worked");
    assert!(failed > 1000, "{failed} runs failed");
}

/// The driver writes ADCAL, ADEN and ADSTART only as the one command of a write that also keeps
/// ADVREGEN, whatever the registers read.
///
/// @relation(SPH-DRV-STM32L4-064, scope=function, role=Verifies)
#[test]
fn each_command_write_keeps_the_regulator_on() {
    let rng: Shared = Rc::new(RefCell::new(Rng(0xD1B5_4A32_D192_ED03)));
    for round in 0..2000 {
        let writes = Rc::new(RefCell::new(Vec::new()));
        let registers = Noise {
            rng: rng.clone(),
            writes: writes.clone(),
            bias: 2 + round % 5,
        };
        let clock = Steps {
            rng: rng.clone(),
            now: 0,
        };
        let config = Config {
            vrefint_cal: 1654,
            first_channel: 5,
            second_channel: 6,
        };
        let mut adc = Adc::new(registers, clock, config).expect("a valid configuration");
        let _ = adc.power_up();
        let _ = adc.run();
        for (offset, value) in writes.borrow().iter() {
            if *offset != CR {
                continue;
            }
            let command = value & (CR_ADCAL | CR_ADEN | CR_ADSTART);
            if command != 0 {
                assert_eq!(command.count_ones(), 1, "0x{value:08X}");
                assert_ne!(
                    value & hs_sophron_stm32l4_adc::regs::CR_ADVREGEN,
                    0,
                    "0x{value:08X}"
                );
            }
        }
    }
}
