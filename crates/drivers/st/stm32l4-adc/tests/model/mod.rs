// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A model of ADC1 of the STM32L431 and of its clock, from RM0394 chapter 16, DS11453 and ES0318.
//! The model panics on each access that the manual forbids (section 16.4.10 and the notes of each
//! register), so a test that passes shows that the driver keeps to the rules of the manual. Time
//! advances by `tick_us` at each register access and at each read of the clock.
#![allow(dead_code, reason = "each test file uses part of the model")]

use std::cell::RefCell;
use std::rc::Rc;

use hs_sophron_stm32l4_adc::regs::{
    CCR, CCR_CKMODE_HCLK_DIV4, CCR_VREFEN, CFGR, CFGR2, CHANNEL_VREFINT, CR, CR_ADCAL, CR_ADCALDIF,
    CR_ADDIS, CR_ADEN, CR_ADSTART, CR_ADSTP, CR_ADVREGEN, CR_DEEPPWD, CR_JADSTART, CR_JADSTP,
    DIFSEL, DR, IER, ISR, ISR_ADRDY, ISR_EOC, ISR_EOS, ISR_EOSMP, ISR_OVR, MAX_COUNT,
    SMP_FIELD_BITS, SMPR1, SMPR1_CHANNELS, SMPR2, SQR1, SQR1_SQ1_SHIFT,
};
use hs_sophron_stm32l4_adc::{Clock, Registers};

/// The factory calibration of the reference of the model: the count of 1212 mV at VDDA = 3.0 V.
pub const CAL: u16 = 1654;
/// The voltage of the internal reference of the model, in mV (DS11453, table 25, typical value).
pub const VREFINT_MV: u32 = 1212;
/// The number of channels of ADC1 (RM0394, section 16.4.4).
pub const CHANNEL_COUNT: usize = 19;
/// The count that a conversion after a long idle time gives in the model.
pub const GARBAGE_COUNT: u32 = 0x0AA5;

/// The longest start-up time of the regulator, in µs (DS11453, table 66).
const REGULATOR_STARTUP_US: u64 = 20;
/// The longest start time of the VREFINT buffer, in µs (DS11453, table 25).
const VREFINT_BUFFER_US: u64 = 12;
/// The time after the end of a calibration in which ADEN does not set: four ADC clock cycles at the
/// lowest ADC clock of 0.14 MHz, rounded up (ES0318, section 2.7.2; DS11453, table 66).
const ADEN_BLOCK_US: u64 = 29;
/// A conversion that starts later than this after the last conversion or calibration can give a
/// wrong result (ES0318, section 2.7.9).
const GARBAGE_AFTER_US: u64 = 1000;
/// The shortest sampling time of VREFINT, in ns (DS11453, table 25).
const MIN_SAMPLING_VREFINT_NS: u64 = 4000;
/// The shortest sampling time of an external channel behind 5 kΩ, in ns: 3093.75 ns rounded up
/// (DS11453, table 67, 12 bits, slow channel, 10 kΩ at 3093.75 ns).
const MIN_SAMPLING_EXTERNAL_NS: u64 = 3094;
/// The sampling times of SMP = 0 to 7, in half ADC clock cycles (RM0394, section 16.4.12).
const SMP_HALF_CYCLES: [u64; 8] = [5, 13, 25, 49, 95, 185, 495, 1281];
/// 12.5 ADC clock cycles of successive approximation, in half cycles (section 16.4.12).
const SAR_HALF_CYCLES: u64 = 25;
/// The calibration time in ADC clock cycles (DS11453, table 66).
const CALIBRATION_CYCLES: u64 = 116;
/// The power-up time of the ADC after ADEN, in ADC clock cycles: one conversion cycle (DS11453,
/// table 66).
const ENABLE_CYCLES: u64 = 15;

/// ADC_CFGR.DISCEN (section 16.7.4).
const CFGR_DISCEN: u32 = 1 << 16;
/// ADC_CFGR.AUTDLY.
const CFGR_AUTDLY: u32 = 1 << 14;
/// ADC_CFGR.CONT.
const CFGR_CONT: u32 = 1 << 13;
/// ADC_CFGR.OVRMOD.
const CFGR_OVRMOD: u32 = 1 << 12;
/// ADC_CFGR.EXTEN[1:0].
const CFGR_EXTEN: u32 = 0b11 << 10;
/// ADC_CFGR.ALIGN.
const CFGR_ALIGN: u32 = 1 << 5;
/// ADC_CFGR.RES[1:0].
const CFGR_RES: u32 = 0b11 << 3;
/// ADC_CFGR.DMAEN.
const CFGR_DMAEN: u32 = 1 << 0;
/// The ADC_CFGR bits that select a mode other than a single, software-triggered, 12-bit,
/// right-aligned conversion without DMA, with OVRMOD = 0.
const CFGR_MODE_BITS: u32 = CFGR_DISCEN
    | CFGR_AUTDLY
    | CFGR_CONT
    | CFGR_OVRMOD
    | CFGR_EXTEN
    | CFGR_ALIGN
    | CFGR_RES
    | CFGR_DMAEN;

/// The mask and the shift of ADC_CCR.CKMODE (section 16.8.2).
pub const CCR_CKMODE_MASK: u32 = 0b11 << 16;
const CCR_CKMODE_SHIFT: u32 = 16;
/// The mask of ADC_CCR.DUAL (section 16.8.2).
const CCR_DUAL_MASK: u32 = 0x1F;
/// The bits of ADC_CR that the manual defines (section 16.7.3).
const CR_KNOWN: u32 = CR_ADCAL
    | CR_ADCALDIF
    | CR_DEEPPWD
    | CR_ADVREGEN
    | CR_JADSTP
    | CR_ADSTP
    | CR_JADSTART
    | CR_ADSTART
    | CR_ADDIS
    | CR_ADEN;
/// The width of one SQx field of ADC_SQR1, with its reserved bit (section 16.7.11).
const SQ_FIELD_BITS: u32 = 6;
const SQ_MASK: u32 = 0x1F;
const SQR1_L_MASK: u32 = 0xF;

/// One conversion sequence in progress.
struct Sequence {
    channels: Vec<u8>,
    index: usize,
    start_us: u64,
    done_us: u64,
}

/// The model.
pub struct Model {
    pub now_us: u64,
    pub tick_us: u64,
    pub hclk_hz: u64,
    pub vdda_mv: u32,
    pub pins_mv: [u32; CHANNEL_COUNT],
    pub stall_calibration: bool,
    pub stall_ready: bool,
    pub stall_conversion: bool,
    pub stall_adstart: bool,
    /// The conversion, counted from 0 over the life of the model, that sets OVR.
    pub overrun_at: Option<usize>,
    pub dr_override: Option<u32>,
    /// Bits that read as 1 in ADC_CR, as if another owner of the ADC had set them.
    pub forced_cr: u32,
    pub isr: u32,
    pub aden: bool,
    pub adstart: bool,
    pub ccr: u32,
    pub smpr1: u32,
    pub smpr2: u32,
    pub cfgr: u32,
    pub cfgr2: u32,
    pub ier: u32,
    pub difsel: u32,
    pub sqr1: u32,
    pub dr: u32,
    /// Each write: the time, the offset and the value.
    pub writes: Vec<(u64, u32, u32)>,
    pub reads: u32,
    /// The time that passes after the next read of ADC_ISR that finds a conversion pending.
    pub preempt_us: Option<u64>,
    /// The channel of each conversion, in order.
    pub converted: Vec<u8>,
    pub calibrations: u32,
    pub calibrated_differential: bool,
    pub calibration_end_us: u64,
    pub aden_set_us: u64,
    pub adrdy_set_us: u64,
    pub garbage_results: u32,
    pub adstart_writes: u32,
    pub adstp_writes: u32,
    deeppwd: bool,
    advregen: bool,
    adcal: bool,
    addis: bool,
    adrdy_seen: bool,
    regulator_ready_us: u64,
    aden_allowed_us: u64,
    buffer_ready_us: u64,
    adrdy_due_us: Option<u64>,
    calibration_due_us: Option<u64>,
    last_activity_us: u64,
    sequence: Option<Sequence>,
}

impl Model {
    /// An ADC in its reset state, behind an AHB clock of 80 MHz, with a supply of 3.3 V and the
    /// dividers of 5.0 V and 3.3 V on channels 5 and 6.
    pub fn new() -> Self {
        let mut pins_mv = [0; CHANNEL_COUNT];
        pins_mv[5] = 2500;
        pins_mv[6] = 1650;
        Self {
            now_us: 0,
            tick_us: 1,
            hclk_hz: 80_000_000,
            vdda_mv: 3300,
            pins_mv,
            stall_calibration: false,
            stall_ready: false,
            stall_conversion: false,
            stall_adstart: false,
            overrun_at: None,
            dr_override: None,
            forced_cr: 0,
            isr: 0,
            aden: false,
            adstart: false,
            ccr: 0,
            smpr1: 0,
            smpr2: 0,
            cfgr: 0x8000_0000,
            cfgr2: 0,
            ier: 0,
            difsel: 0,
            sqr1: 0,
            dr: 0,
            writes: Vec::new(),
            reads: 0,
            preempt_us: None,
            converted: Vec::new(),
            calibrations: 0,
            calibrated_differential: false,
            calibration_end_us: 0,
            aden_set_us: 0,
            adrdy_set_us: 0,
            garbage_results: 0,
            adstart_writes: 0,
            adstp_writes: 0,
            deeppwd: true,
            advregen: false,
            adcal: false,
            addis: false,
            adrdy_seen: false,
            regulator_ready_us: 0,
            aden_allowed_us: 0,
            buffer_ready_us: 0,
            adrdy_due_us: None,
            calibration_due_us: None,
            last_activity_us: 0,
            sequence: None,
        }
    }

    /// The model of a board with a supply at `first_mv` and the supply of the ADC at `supply_mv`.
    /// Each supply reaches its pin through a divider of two (channel 5 and channel 6).
    pub fn dividers(first_mv: u32, supply_mv: u32) -> Self {
        let mut model = Self::new();
        model.vdda_mv = supply_mv;
        model.pins_mv[5] = first_mv / 2;
        model.pins_mv[6] = supply_mv / 2;
        model
    }

    /// Lets `us` pass with no access.
    pub fn advance(&mut self, us: u64) {
        self.now_us += us;
        self.settle();
    }

    /// The time of the first write of `value` to `offset`.
    pub fn write_time(&self, offset: u32, value: u32) -> u64 {
        let found = self
            .writes
            .iter()
            .find(|(_, o, v)| *o == offset && *v == value);
        found.expect("the write was made").0
    }

    /// The sampling time of `channel` in ns, as the model computes it from ADC_SMPR1 and ADC_SMPR2.
    pub fn sampling_ns(&self, channel: u8) -> u64 {
        SMP_HALF_CYCLES[self.smp(channel)] * self.adc_period_ns() / 2
    }

    /// The count that a conversion of `channel` gives, with no fault.
    pub fn count_of(&self, channel: u8) -> u32 {
        let mv = if channel == CHANNEL_VREFINT {
            VREFINT_MV
        } else {
            self.pins_mv[usize::from(channel)]
        };
        ((mv * MAX_COUNT + self.vdda_mv / 2) / self.vdda_mv).min(MAX_COUNT)
    }

    fn smp(&self, channel: u8) -> usize {
        let (register, index) = if channel < SMPR1_CHANNELS {
            (self.smpr1, u32::from(channel))
        } else {
            (self.smpr2, u32::from(channel - SMPR1_CHANNELS))
        };
        ((register >> (SMP_FIELD_BITS * index)) & 0b111) as usize
    }

    fn adc_period_ns(&self) -> u64 {
        let divider = match (self.ccr & CCR_CKMODE_MASK) >> CCR_CKMODE_SHIFT {
            0b01 => 1,
            0b10 => 2,
            0b11 => 4,
            _ => panic!(
                "CKMODE = 0b00 needs the kernel clock, and RCC_CCIPR.ADCSEL selects none \
                 (section 16.4.3)"
            ),
        };
        1_000_000_000 * divider / self.hclk_hz
    }

    fn cycles_us(&self, cycles: u64) -> u64 {
        (cycles * self.adc_period_ns()).div_ceil(1000)
    }

    fn conversion_us(&self, channel: u8) -> u64 {
        let half_cycles = SMP_HALF_CYCLES[self.smp(channel)] + SAR_HALF_CYCLES;
        (half_cycles * self.adc_period_ns() / 2).div_ceil(1000)
    }

    fn disabled_and_idle(&self) -> bool {
        !self.adcal && !self.adstart && !self.addis && !self.aden
    }

    fn cr(&self) -> u32 {
        let bit = |on: bool, mask: u32| if on { mask } else { 0 };
        bit(self.adcal, CR_ADCAL)
            | bit(self.deeppwd, CR_DEEPPWD)
            | bit(self.advregen, CR_ADVREGEN)
            | bit(self.adstart, CR_ADSTART)
            | bit(self.addis, CR_ADDIS)
            | bit(self.aden, CR_ADEN)
            | self.forced_cr
    }

    fn tick(&mut self) {
        self.now_us += self.tick_us;
        self.settle();
    }

    /// Applies each event whose time has come.
    fn settle(&mut self) {
        self.settle_calibration();
        self.settle_ready();
        while self
            .sequence
            .as_ref()
            .is_some_and(|sequence| self.now_us >= sequence.done_us)
            && !self.stall_conversion
        {
            self.complete_conversion();
        }
    }

    fn settle_calibration(&mut self) {
        let Some(end) = self.calibration_due_us.filter(|end| self.now_us >= *end) else {
            return;
        };
        self.adcal = false;
        self.calibration_due_us = None;
        self.calibration_end_us = end;
        self.aden_allowed_us = end + ADEN_BLOCK_US;
        self.last_activity_us = end;
    }

    fn settle_ready(&mut self) {
        let Some(due) = self.adrdy_due_us.filter(|due| self.now_us >= *due) else {
            return;
        };
        self.adrdy_due_us = None;
        self.adrdy_seen = true;
        self.adrdy_set_us = due;
        self.buffer_ready_us = due + VREFINT_BUFFER_US;
        self.isr |= ISR_ADRDY;
    }

    /// Completes the conversion that is due. A result that arrives while EOC is 1 sets OVR, and
    /// with OVRMOD = 0 the ADC keeps the old data (section 16.4.26).
    fn complete_conversion(&mut self) {
        let sequence = self.sequence.as_mut().expect("a sequence is running");
        let channel = sequence.channels[sequence.index];
        let done_us = sequence.done_us;
        let idle_us = sequence.start_us.saturating_sub(self.last_activity_us);
        let first = sequence.index == 0;
        sequence.index += 1;
        let last = sequence.index == sequence.channels.len();
        let mut count = self.count_of(channel);
        if first && idle_us > GARBAGE_AFTER_US {
            count = GARBAGE_COUNT;
            self.garbage_results += 1;
        }
        let injected = self.overrun_at == Some(self.converted.len());
        self.converted.push(channel);
        if injected || self.isr & ISR_EOC != 0 {
            self.isr |= ISR_OVR | ISR_EOC;
        } else {
            self.dr = self.dr_override.unwrap_or(count);
            self.isr |= ISR_EOC;
        }
        self.isr |= ISR_EOSMP;
        self.last_activity_us = done_us;
        self.advance_sequence(last, done_us);
    }

    fn advance_sequence(&mut self, last: bool, done_us: u64) {
        if !last {
            let next = self.sequence.as_ref().expect("a sequence is running");
            let duration = self.conversion_us(next.channels[next.index]);
            let sequence = self.sequence.as_mut().expect("a sequence is running");
            sequence.done_us = done_us + duration;
            return;
        }
        self.sequence = None;
        self.isr |= ISR_EOS;
        if !self.stall_adstart {
            self.adstart = false;
        }
    }

    /// After the first read of ADC_ISR that returns while a conversion is pending, the time jumps
    /// by `preempt_us`, as when another task runs between two accesses of the driver. The read has
    /// already returned its value, and the conversion ends during the jump.
    fn preempt_after_pending_read(&mut self, offset: u32) {
        if offset != ISR || self.sequence.is_none() {
            return;
        }
        if let Some(jump_us) = self.preempt_us.take() {
            self.advance(jump_us);
        }
    }

    fn read(&mut self, offset: u32) -> u32 {
        self.tick();
        self.reads += 1;
        let value = match offset {
            ISR => self.isr,
            IER => self.ier,
            CR => self.cr(),
            CFGR => self.cfgr,
            DR => {
                self.isr &= !ISR_EOC;
                self.dr
            }
            _ => panic!("read of offset 0x{offset:03X} that the model does not hold"),
        };
        self.preempt_after_pending_read(offset);
        value
    }

    fn write(&mut self, offset: u32, value: u32) {
        self.tick();
        self.writes.push((self.now_us, offset, value));
        match offset {
            ISR => self.isr &= !value,
            CR => self.write_cr(value),
            CCR | DIFSEL => self.write_disabled_only(offset, value),
            IER | CFGR | CFGR2 | SMPR1 | SMPR2 | SQR1 => {
                self.write_enabled_idle_only(offset, value)
            }
            _ => panic!("write of offset 0x{offset:03X} that the model does not hold"),
        }
    }

    /// ADC_CCR and ADC_DIFSEL accept a write only while the ADC is disabled (section 16.4.10).
    fn write_disabled_only(&mut self, offset: u32, value: u32) {
        assert!(
            self.disabled_and_idle(),
            "write of offset 0x{offset:03X} while ADEN = 1 or a command is pending (section 16.4.10)"
        );
        if offset == CCR {
            assert_eq!(
                value & CCR_DUAL_MASK,
                0,
                "the model has ADC1 only (section 16.8.2)"
            );
            self.ccr = value;
        } else {
            self.difsel = value;
        }
    }

    /// The configuration registers accept a write only while ADEN = 1 and ADSTART = 0
    /// (section 16.4.10).
    fn write_enabled_idle_only(&mut self, offset: u32, value: u32) {
        assert!(
            self.aden && !self.adstart && !self.addis,
            "write of offset 0x{offset:03X} while ADEN = 0 or ADSTART = 1 (section 16.4.10)"
        );
        match offset {
            IER => self.ier = value,
            CFGR => self.cfgr = value,
            CFGR2 => self.cfgr2 = value,
            SMPR1 => self.smpr1 = value,
            SMPR2 => self.smpr2 = value,
            _ => self.sqr1 = value,
        }
    }

    fn write_cr(&mut self, value: u32) {
        assert_eq!(
            value & !CR_KNOWN,
            0,
            "reserved bits of ADC_CR written (section 16.7.3)"
        );
        assert_eq!(
            value & (CR_JADSTART | CR_JADSTP),
            0,
            "the model has no injected conversions"
        );
        self.write_regulator_bits(value);
        if value & CR_ADCAL != 0 {
            self.start_calibration(value);
        }
        if value & CR_ADEN != 0 {
            self.enable();
        }
        if value & CR_ADSTART != 0 {
            self.start_conversions();
        }
        if value & CR_ADSTP != 0 {
            self.stop_conversions();
        }
        if value & CR_ADDIS != 0 {
            self.disable();
        }
    }

    /// DEEPPWD and ADVREGEN change only while the ADC is disabled (section 16.7.3). A write that
    /// keeps them as they are is no programming of them, so a write of a command bit alone, which
    /// clears ADVREGEN, fails.
    fn write_regulator_bits(&mut self, value: u32) {
        let deeppwd = value & CR_DEEPPWD != 0;
        let advregen = value & CR_ADVREGEN != 0;
        if deeppwd != self.deeppwd || advregen != self.advregen {
            assert!(
                self.disabled_and_idle(),
                "DEEPPWD or ADVREGEN written while the ADC is not disabled (section 16.7.3)"
            );
        }
        if advregen && !self.advregen {
            self.regulator_ready_us = self.now_us + REGULATOR_STARTUP_US;
        }
        self.deeppwd = deeppwd;
        self.advregen = advregen && !deeppwd;
    }

    fn assert_regulator_on(&self, what: &str) {
        assert!(
            !self.deeppwd && self.advregen,
            "{what} while the regulator is off (section 16.4.6)"
        );
        assert!(
            self.now_us >= self.regulator_ready_us,
            "{what} before the start-up time of the regulator (DS11453, table 66)"
        );
    }

    fn start_calibration(&mut self, value: u32) {
        self.assert_regulator_on("ADCAL set");
        assert!(
            self.disabled_and_idle(),
            "ADCAL set while ADEN = 1 or a command is pending (section 16.4.10)"
        );
        self.adcal = true;
        self.calibrations += 1;
        self.calibrated_differential = value & CR_ADCALDIF != 0;
        self.calibration_due_us = if self.stall_calibration {
            None
        } else {
            Some(self.now_us + self.cycles_us(CALIBRATION_CYCLES))
        };
    }

    fn enable(&mut self) {
        self.assert_regulator_on("ADEN set");
        assert!(
            self.disabled_and_idle(),
            "ADEN set while ADC_CR holds a command bit (section 16.7.3)"
        );
        assert!(
            self.now_us >= self.aden_allowed_us,
            "ADEN set within four ADC clock cycles after ADCAL (ES0318, section 2.7.2)"
        );
        self.aden = true;
        self.aden_set_us = self.now_us;
        self.adrdy_due_us = if self.stall_ready {
            None
        } else {
            Some(self.now_us + self.cycles_us(ENABLE_CYCLES))
        };
    }

    fn start_conversions(&mut self) {
        assert!(
            self.aden && !self.addis && self.adrdy_seen && !self.adcal,
            "ADSTART set while the ADC is not enabled and ready (section 16.7.3)"
        );
        assert!(
            !self.adstart,
            "ADSTART written while ADSTART = 1 (section 16.4.10)"
        );
        assert_eq!(
            self.isr & ISR_EOC,
            0,
            "ADSTART set while EOC is 1 (section 16.4.15)"
        );
        assert_eq!(
            self.cfgr & CFGR_MODE_BITS,
            0,
            "the model converts in single mode with a software trigger, 12 bits, right aligned, \
             OVRMOD = 0"
        );
        self.adstart_writes += 1;
        self.adstart = true;
        let length = usize::try_from(self.sqr1 & SQR1_L_MASK).expect("four bits") + 1;
        let channels: Vec<u8> = (0..length.min(4))
            .map(|index| {
                let shift = SQR1_SQ1_SHIFT + SQ_FIELD_BITS * u32::try_from(index).expect("small");
                u8::try_from((self.sqr1 >> shift) & SQ_MASK).expect("five bits")
            })
            .collect();
        for channel in &channels {
            self.check_channel(*channel);
        }
        let duration = self.conversion_us(channels[0]);
        self.sequence = Some(Sequence {
            channels,
            index: 0,
            start_us: self.now_us,
            done_us: self.now_us + duration,
        });
    }

    /// A channel that is converted needs its sampling time (DS11453, tables 25 and 67) and, for
    /// VREFINT, VREFEN and the start time of the buffer (RM0394, section 16.4.34).
    fn check_channel(&self, channel: u8) {
        let minimum = if channel == CHANNEL_VREFINT {
            assert!(
                self.ccr & CCR_VREFEN != 0,
                "VREFINT converted while VREFEN = 0"
            );
            assert!(
                self.now_us >= self.buffer_ready_us,
                "VREFINT converted before the start time of its buffer (DS11453, table 25)"
            );
            MIN_SAMPLING_VREFINT_NS
        } else {
            MIN_SAMPLING_EXTERNAL_NS
        };
        let sampling = self.sampling_ns(channel);
        assert!(
            sampling >= minimum,
            "channel {channel} samples for {sampling} ns, and needs {minimum} ns"
        );
    }

    /// ADSTP is allowed only while ADSTART = 1 and ADDIS = 0 (section 16.7.3).
    fn stop_conversions(&mut self) {
        assert!(
            self.adstart && !self.addis,
            "ADSTP set while ADSTART = 0 (section 16.7.3)"
        );
        self.adstp_writes += 1;
        self.sequence = None;
        self.adstart = false;
    }

    /// ADDIS is allowed only while ADEN = 1 and no conversion is ongoing (section 16.7.3).
    fn disable(&mut self) {
        assert!(
            self.aden && !self.adstart,
            "ADDIS set while ADEN = 0 or a conversion is ongoing (section 16.7.3)"
        );
        self.aden = false;
        self.adrdy_seen = false;
        self.isr &= !ISR_ADRDY;
    }
}

/// The model, shared between the register handle and the clock handle.
pub type Shared = Rc<RefCell<Model>>;

/// The register handle of the driver.
pub struct Regs(pub Shared);

/// The clock handle of the driver.
pub struct Time(pub Shared);

impl Registers for Regs {
    fn read(&mut self, offset: u32) -> u32 {
        self.0.borrow_mut().read(offset)
    }

    fn write(&mut self, offset: u32, value: u32) {
        self.0.borrow_mut().write(offset, value);
    }
}

impl Clock for Time {
    fn now_us(&mut self) -> u64 {
        let mut model = self.0.borrow_mut();
        model.tick();
        model.now_us
    }
}

/// The handles of `model`, and the model itself for the checks of a test.
pub fn handles(model: Model) -> (Regs, Time, Shared) {
    let shared = Rc::new(RefCell::new(model));
    (Regs(shared.clone()), Time(shared.clone()), shared)
}

/// The configuration of the tests: channels 5 and 6.
pub fn config() -> hs_sophron_stm32l4_adc::Config {
    hs_sophron_stm32l4_adc::Config {
        vrefint_cal: CAL,
        first_channel: 5,
        second_channel: 6,
    }
}

/// The driver over `model`, not yet powered up.
pub fn driver(model: Model) -> (hs_sophron_stm32l4_adc::Adc<Regs, Time>, Shared) {
    let (regs, time, shared) = handles(model);
    let adc =
        hs_sophron_stm32l4_adc::Adc::new(regs, time, config()).expect("a valid configuration");
    (adc, shared)
}

/// The driver over `model`, powered up.
pub fn powered_up(model: Model) -> (hs_sophron_stm32l4_adc::Adc<Regs, Time>, Shared) {
    let (mut adc, shared) = driver(model);
    adc.power_up().expect("the power-up works on the model");
    (adc, shared)
}

/// The value of ADC_CCR that the requirements SPH-DRV-STM32L4-066 and SPH-DRV-STM32L4-067 give.
pub const EXPECTED_CCR: u32 = CCR_CKMODE_HCLK_DIV4 | CCR_VREFEN;
