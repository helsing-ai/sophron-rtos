// @relation(SPH-DRV-STM32L4-066, SPH-DRV-STM32L4-067, SPH-DRV-STM32L4-069, SPH-DRV-STM32L4-070, SPH-DRV-STM32L4-072, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The registers of the ADC of the STM32L4 that the driver uses, as offsets from the base address
//! of the ADC block (RM0394, section 16.9, table 76: ADC1 at offset 0x000, the common registers at
//! offset 0x300), and the values that the driver writes.

/// The offset of ADC_ISR (RM0394, section 16.7.1).
pub const ISR: u32 = 0x00;
/// The offset of ADC_IER (section 16.7.2).
pub const IER: u32 = 0x04;
/// The offset of ADC_CR (section 16.7.3).
pub const CR: u32 = 0x08;
/// The offset of ADC_CFGR (section 16.7.4).
pub const CFGR: u32 = 0x0C;
/// The offset of ADC_CFGR2 (section 16.7.5).
pub const CFGR2: u32 = 0x10;
/// The offset of ADC_SMPR1, which holds the sampling times of channels 0 to 9 (section 16.7.6).
pub const SMPR1: u32 = 0x14;
/// The offset of ADC_SMPR2, which holds the sampling times of channels 10 to 18 (section 16.7.7).
pub const SMPR2: u32 = 0x18;
/// The offset of ADC_SQR1 (section 16.7.11).
pub const SQR1: u32 = 0x30;
/// The offset of ADC_DR (section 16.7.15).
pub const DR: u32 = 0x40;
/// The offset of ADC_DIFSEL (section 16.7.21).
pub const DIFSEL: u32 = 0xB0;
/// The offset of ADC_CCR, the common control register (section 16.8.2).
pub const CCR: u32 = 0x308;

/// ADC_ISR.ADRDY: the ADC is ready to convert (rc_w1).
pub const ISR_ADRDY: u32 = 1 << 0;
/// ADC_ISR.EOSMP: the end of the sampling phase (rc_w1).
pub const ISR_EOSMP: u32 = 1 << 1;
/// ADC_ISR.EOC: the end of a regular conversion. A read of ADC_DR also clears it (rc_w1).
pub const ISR_EOC: u32 = 1 << 2;
/// ADC_ISR.EOS: the end of a regular sequence (rc_w1).
pub const ISR_EOS: u32 = 1 << 3;
/// ADC_ISR.OVR: an overrun of a regular conversion (rc_w1).
pub const ISR_OVR: u32 = 1 << 4;
/// The flags that the driver clears before a conversion: EOC, EOS, OVR and EOSMP.
pub const ISR_CLEAR: u32 = ISR_EOC | ISR_EOS | ISR_OVR | ISR_EOSMP;

/// ADC_CR.ADCAL: starts the calibration, and reads 1 until it ends (rs).
pub const CR_ADCAL: u32 = 1 << 31;
/// ADC_CR.ADCALDIF: the calibration is for differential inputs.
pub const CR_ADCALDIF: u32 = 1 << 30;
/// ADC_CR.DEEPPWD: the ADC is in deep power-down. It is 1 after a reset.
pub const CR_DEEPPWD: u32 = 1 << 29;
/// ADC_CR.ADVREGEN: the voltage regulator of the ADC is on.
pub const CR_ADVREGEN: u32 = 1 << 28;
/// ADC_CR.JADSTP: stops an injected conversion (rs).
pub const CR_JADSTP: u32 = 1 << 5;
/// ADC_CR.ADSTP: stops a regular conversion (rs).
pub const CR_ADSTP: u32 = 1 << 4;
/// ADC_CR.JADSTART: starts an injected conversion (rs).
pub const CR_JADSTART: u32 = 1 << 3;
/// ADC_CR.ADSTART: starts a regular conversion. The ADC clears it at the end of a sequence in
/// single mode with a software trigger (rs).
pub const CR_ADSTART: u32 = 1 << 2;
/// ADC_CR.ADDIS: disables the ADC (rs).
pub const CR_ADDIS: u32 = 1 << 1;
/// ADC_CR.ADEN: enables the ADC (rs).
pub const CR_ADEN: u32 = 1 << 0;
/// The bits of ADC_CR that software sets and hardware clears (rs). A write of 0 to one of them has
/// no effect (RM0394, section 1.2), so a read-modify-write masks them out and sets the one command
/// that it needs. All of them are 0 while nobody uses the ADC, so that the ADC accepts a write of
/// DEEPPWD, ADVREGEN and ADCAL (section 16.7.3).
pub const CR_COMMANDS: u32 =
    CR_ADCAL | CR_JADSTP | CR_ADSTP | CR_JADSTART | CR_ADSTART | CR_ADDIS | CR_ADEN;
/// ADC_CR while the ADC is enabled and idle: the ADC accepts a write of ADSTART and of the
/// configuration registers (section 16.4.10).
pub const CR_ENABLED_IDLE: u32 = CR_ADEN;

/// ADC_CFGR.JQDIS: the queue of injected contexts is disabled. It is 1 after a reset, and the
/// driver keeps it (section 16.7.4).
pub const CFGR_JQDIS: u32 = 1 << 31;
/// The value that the driver writes to ADC_CFGR (SPH-DRV-STM32L4-072): CONT = 0, EXTEN = 0b00,
/// ALIGN = 0, RES = 0b00 (12 bits), OVRMOD = 0, DISCEN = 0, DMAEN = 0 and no analog watchdog
/// (section 16.7.4).
pub const CFGR_VALUE: u32 = CFGR_JQDIS;

/// The shift of ADC_SQR1.SQ1, bits 10:6, the first conversion of the sequence.
pub const SQR1_SQ1_SHIFT: u32 = 6;
/// ADC_SQR1.L = 0b0000: a sequence of one conversion.
pub const SQR1_L_ONE: u32 = 0;

/// The number of bits of one SMPx field of ADC_SMPR1 and ADC_SMPR2 (sections 16.7.6, 16.7.7).
pub const SMP_FIELD_BITS: u32 = 3;
/// The number of channels that ADC_SMPR1 holds: channels 0 to 9. ADC_SMPR2 holds channels 10 to 18.
pub const SMPR1_CHANNELS: u8 = 10;
/// SMPx = 0b101: a sampling time of 92.5 ADC clock cycles (section 16.4.12).
pub const SMP_92_5: u32 = 0b101;
/// The sampling time of channel 0 (SPH-DRV-STM32L4-069). At an ADC clock of 20 MHz, 92.5 cycles are
/// 4.625 µs.
pub const SMP_VREFINT: u32 = SMP_92_5;
/// The sampling time of an external channel (SPH-DRV-STM32L4-070). At an ADC clock of 20 MHz, 92.5
/// cycles are 4.625 µs.
pub const SMP_EXTERNAL: u32 = SMP_92_5;

/// ADC_CCR.CKMODE = 0b11: the ADC clock is HCLK divided by 4, with no kernel clock of the RCC
/// (section 16.8.2).
pub const CCR_CKMODE_HCLK_DIV4: u32 = 0b11 << 16;
/// ADC_CCR.VREFEN: enables the VREFINT channel.
pub const CCR_VREFEN: u32 = 1 << 22;
/// The value that the driver writes to ADC_CCR (SPH-DRV-STM32L4-066, SPH-DRV-STM32L4-067): HCLK/4,
/// VREFEN, PRESC = 0, DUAL = 0 (independent mode), and the temperature sensor and VBAT channels
/// off.
pub const CCR_VALUE: u32 = CCR_CKMODE_HCLK_DIV4 | CCR_VREFEN;

/// The channel of VREFINT on ADC1 (section 16.4.11).
pub const CHANNEL_VREFINT: u8 = 0;
/// The highest external channel that the driver converts: channels 17 and 18 are the temperature
/// sensor and VBAT/3, which need ADC_CCR.CH17SEL and ADC_CCR.CH18SEL (section 16.4.4).
pub const CHANNEL_LAST_EXTERNAL: u8 = 16;
/// The highest result of a 12-bit conversion (section 16.4.34).
pub const MAX_COUNT: u32 = 4095;
