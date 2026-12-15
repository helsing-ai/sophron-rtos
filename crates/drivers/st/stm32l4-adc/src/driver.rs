// @relation(SPH-DRV-STM32L4-060, SPH-DRV-STM32L4-061, SPH-DRV-STM32L4-062, SPH-DRV-STM32L4-063, SPH-DRV-STM32L4-064, SPH-DRV-STM32L4-065, SPH-DRV-STM32L4-068, SPH-DRV-STM32L4-071, SPH-DRV-STM32L4-073, SPH-DRV-STM32L4-074, SPH-DRV-STM32L4-075, SPH-DRV-STM32L4-076, SPH-DRV-STM32L4-077, SPH-DRV-STM32L4-078, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The driver: the power-up with its calibration, and the run of conversions.

use crate::regs::{
    CCR, CCR_VALUE, CFGR, CFGR_VALUE, CFGR2, CHANNEL_LAST_EXTERNAL, CHANNEL_VREFINT, CR, CR_ADCAL,
    CR_ADEN, CR_ADSTART, CR_ADVREGEN, CR_COMMANDS, CR_ENABLED_IDLE, DIFSEL, DR, IER, ISR,
    ISR_ADRDY, ISR_CLEAR, ISR_EOS, ISR_OVR, MAX_COUNT, SMP_EXTERNAL, SMP_FIELD_BITS, SMP_VREFINT,
    SMPR1, SMPR1_CHANNELS, SMPR2, SQR1, SQR1_L_ONE, SQR1_SQ1_SHIFT,
};
use crate::{Clock, Registers};

/// The wait between ADVREGEN and ADCAL, in µs: tADCVREG_STUP of DS11453, table 66
/// (SPH-DRV-STM32L4-062).
pub const REGULATOR_STARTUP_US: u64 = 20;
/// The wait between the end of the calibration and ADEN, in µs: four ADC clock cycles at 0.14 MHz,
/// rounded up (ES0318, section 2.7.2, and DS11453, table 66; SPH-DRV-STM32L4-063).
pub const POST_CALIBRATION_US: u64 = 29;
/// The wait between ADRDY and the first conversion, in µs: the start time of the VREFINT buffer of
/// DS11453, table 25 (SPH-DRV-STM32L4-068).
pub const VREFINT_BUFFER_US: u64 = 12;
/// The longest wait for the end of the calibration, in µs: two times 116 ADC clock cycles at
/// 0.14 MHz, rounded up (DS11453, table 66; SPH-DRV-STM32L4-071).
pub const CALIBRATION_TIMEOUT_US: u64 = 1658;
/// The longest wait for ADRDY, for the end of a conversion and for ADSTART to clear, in µs: two
/// times 653 ADC clock cycles at 0.14 MHz, rounded up (DS11453, table 66; SPH-DRV-STM32L4-071).
pub const FLAG_TIMEOUT_US: u64 = 9329;

/// One bounded wait for a flag of the ADC: the driver reads `offset` until `value & mask` equals
/// `expected`, at most `timeout_us`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wait {
    /// The register that the driver reads.
    pub offset: u32,
    /// The bits that the driver compares.
    pub mask: u32,
    /// The value of the bits that ends the wait.
    pub expected: u32,
    /// The longest wait, in µs.
    pub timeout_us: u64,
}

impl Wait {
    /// ADCAL clears when the calibration ends (RM0394, section 16.4.8).
    pub const CALIBRATION: Wait = Wait {
        offset: CR,
        mask: CR_ADCAL,
        expected: 0,
        timeout_us: CALIBRATION_TIMEOUT_US,
    };
    /// ADRDY sets when the ADC is ready (section 16.4.9).
    pub const READY: Wait = Wait {
        offset: ISR,
        mask: ISR_ADRDY,
        expected: ISR_ADRDY,
        timeout_us: FLAG_TIMEOUT_US,
    };
    /// EOS sets when the conversion ends (section 16.4.24).
    pub const END_OF_SEQUENCE: Wait = Wait {
        offset: ISR,
        mask: ISR_EOS,
        expected: ISR_EOS,
        timeout_us: FLAG_TIMEOUT_US,
    };
    /// ADSTART clears after the end of the sequence (section 16.4.15).
    pub const IDLE: Wait = Wait {
        offset: CR,
        mask: CR_ADSTART,
        expected: 0,
        timeout_us: FLAG_TIMEOUT_US,
    };
}

/// A failure of the configuration, of the power-up or of a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The factory calibration of VREFINT is 0 or above 4095 (SPH-DRV-STM32L4-077). The value is
    /// the one given.
    BadCalibration(u16),
    /// A channel is 0 or above 16 (SPH-DRV-STM32L4-076). The value is the one given.
    BadChannel(u8),
    /// ADC_CR holds a bit that shows another owner of the ADC, or an earlier failure
    /// (SPH-DRV-STM32L4-065). The value is ADC_CR. An RCC reset of the ADC clears the state.
    InUse(u32),
    /// The ADC is not powered up, or an earlier wait timed out. An RCC reset of the ADC and a new
    /// power-up recover it.
    NotReady,
    /// ADC_CR shows that the ADC is not enabled and idle, so the driver starts no conversion
    /// (SPH-DRV-STM32L4-074). The value is ADC_CR.
    NotIdle(u32),
    /// A wait did not end in time (SPH-DRV-STM32L4-071).
    Timeout(Wait),
    /// ADC_ISR.OVR was 1 at the end of a conversion (SPH-DRV-STM32L4-075).
    Overrun,
    /// ADC_DR held a value above 4095 (SPH-DRV-STM32L4-078). The value is ADC_DR.
    BadResult(u32),
}

/// The configuration of the ADC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// The factory calibration of VREFINT, from the system memory (DS11453, table 9). The owner
    /// reads it: the driver reads no system memory.
    pub vrefint_cal: u16,
    /// The first external channel of a run, 1 to 16.
    pub first_channel: u8,
    /// The second external channel of a run, 1 to 16.
    pub second_channel: u8,
}

impl Config {
    /// Refuses a calibration value and a channel that the driver cannot use (SPH-DRV-STM32L4-076,
    /// SPH-DRV-STM32L4-077).
    fn check(self) -> Result<(), Error> {
        if self.vrefint_cal == 0 || u32::from(self.vrefint_cal) > MAX_COUNT {
            return Err(Error::BadCalibration(self.vrefint_cal));
        }
        for channel in [self.first_channel, self.second_channel] {
            if channel == CHANNEL_VREFINT || channel > CHANNEL_LAST_EXTERNAL {
                return Err(Error::BadChannel(channel));
            }
        }
        Ok(())
    }
}

/// The counts of one run: the internal reference and the two external channels, each a 12-bit
/// right-aligned result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    /// The count of VREFINT, channel 0.
    pub vrefint: u16,
    /// The count of `Config::first_channel`.
    pub first: u16,
    /// The count of `Config::second_channel`.
    pub second: u16,
}

/// The ADC.
pub struct Adc<R: Registers, C: Clock> {
    registers: R,
    clock: C,
    config: Config,
    ready: bool,
}

impl<R: Registers, C: Clock> Adc<R, C> {
    /// A driver for `config`. It refuses a configuration that it cannot use, and makes no register
    /// access. The ADC is off until [`Adc::power_up`] succeeds.
    pub fn new(registers: R, clock: C, config: Config) -> Result<Self, Error> {
        config.check()?;
        Ok(Self {
            registers,
            clock,
            config,
            ready: false,
        })
    }

    /// Gives the registers and the clock back.
    pub fn release(self) -> (R, C) {
        (self.registers, self.clock)
    }

    /// True after a power-up that succeeded and before a wait that timed out.
    pub fn is_ready(&self) -> bool {
        self.ready
    }

    /// The factory calibration of VREFINT that the driver checked. The scale of a count to a
    /// voltage uses it (SPH-DRV-STM32L4-060).
    pub fn vrefint_cal(&self) -> u16 {
        self.config.vrefint_cal
    }

    /// Powers up the ADC: exits deep power-down, starts the regulator, selects the clock,
    /// calibrates the ADC, enables it and sets the sampling times and the conversion mode
    /// (SPH-DRV-STM32L4-061, SPH-DRV-STM32L4-060). It refuses an ADC that another owner uses before
    /// it writes a register. It gives up at the first wait that times out and then writes no
    /// register; the owner resets the ADC through RCC before it calls this function again.
    pub fn power_up(&mut self) -> Result<(), Error> {
        self.refuse_in_use()?;
        self.ready = false;
        self.start_regulator();
        self.select_clock_and_inputs();
        self.calibrate()?;
        self.enable()?;
        self.configure_conversions();
        self.delay_us(VREFINT_BUFFER_US);
        self.ready = true;
        Ok(())
    }

    /// Reads ADC_CR and refuses the power-up when a bit shows that the ADC is in use
    /// (SPH-DRV-STM32L4-065).
    fn refuse_in_use(&mut self) -> Result<(), Error> {
        let cr = self.registers.read(CR);
        if cr & CR_COMMANDS != 0 {
            return Err(Error::InUse(cr));
        }
        Ok(())
    }

    /// Clears DEEPPWD, sets ADVREGEN and waits for the start-up time of the regulator (RM0394,
    /// section 16.4.6; SPH-DRV-STM32L4-062).
    fn start_regulator(&mut self) {
        self.registers.write(CR, 0);
        self.registers.write(CR, CR_ADVREGEN);
        self.delay_us(REGULATOR_STARTUP_US);
    }

    /// Selects the ADC clock and the single-ended inputs, which the ADC accepts only while it is
    /// disabled (section 16.4.10; SPH-DRV-STM32L4-066, SPH-DRV-STM32L4-067, SPH-DRV-STM32L4-064).
    fn select_clock_and_inputs(&mut self) {
        self.registers.write(CCR, CCR_VALUE);
        self.registers.write(DIFSEL, 0);
    }

    /// Calibrates for single-ended inputs (ADCALDIF = 0) and waits for the end (section 16.4.8).
    /// ADEN cannot be set for four ADC clock cycles after the end (ES0318, section 2.7.2), so the
    /// driver waits for that time (SPH-DRV-STM32L4-063).
    fn calibrate(&mut self) -> Result<(), Error> {
        self.registers.write(CR, CR_ADVREGEN | CR_ADCAL);
        self.wait(Wait::CALIBRATION)?;
        self.delay_us(POST_CALIBRATION_US);
        Ok(())
    }

    /// Clears ADRDY, sets ADEN and waits for ADRDY (section 16.4.9).
    fn enable(&mut self) -> Result<(), Error> {
        self.registers.write(ISR, ISR_ADRDY);
        self.registers.write(CR, CR_ADVREGEN | CR_ADEN);
        self.wait(Wait::READY)?;
        Ok(())
    }

    /// Writes the conversion mode and the sampling times, which the ADC accepts while it is enabled
    /// and ADSTART is 0 (section 16.4.10; SPH-DRV-STM32L4-072, SPH-DRV-STM32L4-069,
    /// SPH-DRV-STM32L4-070).
    fn configure_conversions(&mut self) {
        let (smpr1, smpr2) = sampling_registers(self.config);
        self.registers.write(CFGR, CFGR_VALUE);
        self.registers.write(CFGR2, 0);
        self.registers.write(IER, 0);
        self.registers.write(SMPR1, smpr1);
        self.registers.write(SMPR2, smpr2);
    }

    /// Waits at least `us`. The clock must advance, or the wait does not end.
    fn delay_us(&mut self, us: u64) {
        let start = self.clock.now_us();
        // The clock counts whole microseconds, and the first read can come just before a tick, so
        // the wait ends only after one tick more than `us` (SPH-DRV-STM32L4-060).
        while self.clock.now_us().saturating_sub(start) <= us {}
    }

    /// Reads the register of `wait` until the flag has its value, and gives the last value. The
    /// clock is read before the register, so a flag that is still wrong at a read that starts after
    /// `wait.timeout_us` is a timeout, even when another task ran between the two reads. The ADC is
    /// then not ready any more (SPH-DRV-STM32L4-071).
    fn wait(&mut self, wait: Wait) -> Result<u32, Error> {
        let start = self.clock.now_us();
        loop {
            let elapsed = self.clock.now_us().saturating_sub(start);
            let value = self.registers.read(wait.offset);
            if value & wait.mask == wait.expected {
                return Ok(value);
            }
            if elapsed > wait.timeout_us {
                self.ready = false;
                return Err(Error::Timeout(wait));
            }
        }
    }
}

/// The values of ADC_SMPR1 and ADC_SMPR2 for the sampling times of channel 0 and of the two
/// external channels. ADC_SMPR1 holds the fields of channels 0 to 9, and ADC_SMPR2 those of
/// channels 10 to 18.
fn sampling_registers(config: Config) -> (u32, u32) {
    let fields = [
        (CHANNEL_VREFINT, SMP_VREFINT),
        (config.first_channel, SMP_EXTERNAL),
        (config.second_channel, SMP_EXTERNAL),
    ];
    let mut smpr1 = 0;
    let mut smpr2 = 0;
    for (channel, smp) in fields {
        if channel < SMPR1_CHANNELS {
            let shift = SMP_FIELD_BITS.saturating_mul(u32::from(channel));
            smpr1 |= smp.checked_shl(shift).unwrap_or(0);
        } else {
            let index = channel.saturating_sub(SMPR1_CHANNELS);
            let shift = SMP_FIELD_BITS.saturating_mul(u32::from(index));
            smpr2 |= smp.checked_shl(shift).unwrap_or(0);
        }
    }
    (smpr1, smpr2)
}

/// The value of ADC_SQR1 for a sequence of one conversion of `channel`.
fn sequence_of_one(channel: u8) -> u32 {
    (u32::from(channel) << SQR1_SQ1_SHIFT) | SQR1_L_ONE
}

impl<R: Registers, C: Clock> Adc<R, C> {
    /// Runs one conversion each of channel 0, channel 0, the first and the second channel, and
    /// gives the last three counts. The first result is rejected: a conversion that starts more
    /// than 1 ms after the calibration or the last conversion can be wrong (ES0318, section 2.7.9;
    /// SPH-DRV-STM32L4-073). A run needs a ready ADC.
    pub fn run(&mut self) -> Result<Run, Error> {
        if !self.ready {
            return Err(Error::NotReady);
        }
        self.convert(CHANNEL_VREFINT)?;
        let vrefint = self.convert(CHANNEL_VREFINT)?;
        let first = self.convert(self.config.first_channel)?;
        let second = self.convert(self.config.second_channel)?;
        Ok(Run {
            vrefint,
            first,
            second,
        })
    }

    /// Converts `channel` once. It starts only from an enabled, idle ADC, with the flags of an
    /// earlier conversion cleared (SPH-DRV-STM32L4-074), and reads the result before it gives it
    /// back, so that ADC_DR holds the result until then (SPH-DRV-STM32L4-073). An overrun or a
    /// result above 4095 is a failure, with the flags cleared (SPH-DRV-STM32L4-075,
    /// SPH-DRV-STM32L4-078).
    fn convert(&mut self, channel: u8) -> Result<u16, Error> {
        let cr = self.registers.read(CR);
        if cr & CR_COMMANDS != CR_ENABLED_IDLE {
            return Err(Error::NotIdle(cr));
        }
        self.registers.write(ISR, ISR_CLEAR);
        self.registers.write(SQR1, sequence_of_one(channel));
        self.registers.write(CR, CR_ADVREGEN | CR_ADSTART);
        let isr = self.wait(Wait::END_OF_SEQUENCE)?;
        let count = self.registers.read(DR);
        self.wait(Wait::IDLE)?;
        if isr & ISR_OVR != 0 {
            self.registers.write(ISR, ISR_CLEAR);
            return Err(Error::Overrun);
        }
        let result = u16::try_from(count)
            .ok()
            .filter(|value| u32::from(*value) <= MAX_COUNT);
        let Some(result) = result else {
            self.registers.write(ISR, ISR_CLEAR);
            return Err(Error::BadResult(count));
        };
        self.registers.write(ISR, ISR_CLEAR);
        Ok(result)
    }
}

#[cfg(test)]
mod tests;
