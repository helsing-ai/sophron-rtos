// @relation(SPH-CHIP-U5-002, SPH-CHIP-U5-003, SPH-CHIP-U5-004, SPH-CHIP-U5-005, SPH-CHIP-U5-006, SPH-CHIP-U5-007, SPH-CHIP-U5-008, SPH-CHIP-U5-009, SPH-CHIP-U5-010, SPH-CHIP-U5-011, SPH-CHIP-U5-012, SPH-CHIP-U5-027, SPH-CHIP-U5-013, SPH-CHIP-U5-014, SPH-CHIP-U5-016, SPH-CHIP-U5-017, SPH-CHIP-U5-018, SPH-CHIP-U5-020, SPH-CHIP-U5-021, SPH-CHIP-U5-022, SPH-CHIP-U5-023, SPH-CHIP-U5-024, SPH-CHIP-U5-025, SPH-PORT-027, SPH-SHIM-027, SPH-SUP-010, SPH-SUP-011, SPH-PORT-059, SPH-PORT-060, SPH-PORT-061, SPH-PORT-065, SPH-PORT-071, SPH-PORT-085, SPH-PORT-087, SPH-PORT-091, SPH-PORT-096, SPH-PORT-097, SPH-PORT-098, SPH-PORT-099, SPH-PORT-100, SPH-PORT-101, SPH-STK-054, SPH-PORT-108, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The register access of the chip layer for the STM32U5. Each address is the Secure alias from
//! RM0456, and each register is a constant that the compiler checks (SPH-PORT-096, SPH-CHIP-U5-003).

use crate::blocks::{MPCBB_RAMS, SECURE_WORD, lock_words, privilege_word, super_blocks};
use crate::clock::{ALARM_IRQ, Clock, alarm_compare};
use crate::clocks::{
    CFGR1_SW, CFGR1_SWS, CFGR2_VALUE, SETTING, SW_HSI16, SW_PLL1, TIMER_PRESCALER, VOSR_BOOSTEN,
    VOSR_BOOSTRDY, VOSR_VOS_RANGE1, VOSR_VOSRDY, flash_acr, kernel_clocks_on_hsi16,
};
use crate::controlled::{ControlledPin, Stop};
use crate::crc_unit::{
    CR_VALUE, CRC_INITIAL, CRC_POLYNOMIAL, data_word, finish, in_flash, unit_writes,
};
use crate::device_id::{UID_WORDS, device_id_of};
use crate::icache::{CR_CACHEINV, CR_DISABLED, CR_ENABLED, CR_INVALIDATE, SR_BUSYF};
use crate::identity::{DBGMCU_IDCODE, is_stm32u575_585};
use crate::lines::{InterruptLine, falls, line_bit, pending_bits, port_selection, rises};
use crate::locks::{CSLCKR_VALUE, TZSC_CR_LCK};
use crate::mechanisms::SAFETY_MECHANISMS;
use crate::nmi::{eccr_clear, flash_size_of, report_address};
use crate::peripherals::{
    SECURABLE, TaskPeripheral, TzscBits, clock_enables, port_clock, reset_bits, tzsc_privilege,
};
use crate::pins::{OutputType, PORT_COUNT, Pin, wide};
use crate::ram::TESTED_RAM;
use crate::registers::{Areas, RCC, reg};
use crate::reset::{
    READY_POLLS, ResetSteps, SLEEP_CLOCK_OFFSETS, SLEEP_CLOCKS_RESET, reset_sequence,
};
use crate::restore::{PortState, level_word, restored};
use crate::selftest::{FLASH_ERRORS_STEP, SELF_TEST_STEPS, eccc_clear, no_corrected_error};
use crate::supply::{SVMCR_IO2SV, SVMCR_IO2VMEN, SVMSR_VDDIO2RDY, VDDIO2_POLLS, is_vddio2_pin};
use core::marker::PhantomData;
use hs_sophron_register::{Register, RegisterArray};
use hs_sophron_shim_core::{
    AfterRamTest, Area, Chip, Mechanism, Processor, Ram, RamAccess, RamFault, RamPass, RamPlan,
    SafeStateSteps, SelfTestStep, apply_safe_state, start_up_ram_test, test_rams,
};
use hs_sophron_table::RegionEntry;
use hs_sophron_task::{DeviceId, TaskIndex};

/// DBGMCU_IDCODE (RM0456, section 75.12.4).
const IDCODE: Register<u32> = reg::<DBGMCU_IDCODE, 0>();

const RCC_CR: Register<u32> = reg::<RCC, 0x00>();
const RCC_CFGR1: Register<u32> = reg::<RCC, 0x1C>();
const RCC_CFGR2: Register<u32> = reg::<RCC, 0x20>();
const RCC_PLL1CFGR: Register<u32> = reg::<RCC, 0x28>();
const RCC_PLL1DIVR: Register<u32> = reg::<RCC, 0x34>();
const RCC_AHB2RSTR1: Register<u32> = reg::<RCC, 0x64>();
const RCC_APB1RSTR1: Register<u32> = reg::<RCC, 0x74>();
const RCC_APB2RSTR: Register<u32> = reg::<RCC, 0x7C>();
const RCC_AHB1ENR: Register<u32> = reg::<RCC, 0x88>();
/// RCC_CIFR: the flags of the clock interrupts (RM0456, section 11.8.19).
const RCC_CIFR: Register<u32> = reg::<RCC, 0x54>();
const RCC_AHB2ENR1: Register<u32> = reg::<RCC, 0x8C>();
const RCC_AHB3ENR: Register<u32> = reg::<RCC, 0x94>();
const RCC_APB1ENR1: Register<u32> = reg::<RCC, 0x9C>();
const RCC_APB2ENR: Register<u32> = reg::<RCC, 0xA4>();
const RCC_APB3ENR: Register<u32> = reg::<RCC, 0xA8>();
const RCC_CCIPR1: Register<u32> = reg::<RCC, 0xE0>();
/// The Sleep and Stop clock registers, at the offsets of [`SLEEP_CLOCK_OFFSETS`] (SPH-CHIP-U5-028).
const RCC_SMENR: [Register<u32>; 8] = [
    reg::<RCC, { SLEEP_CLOCK_OFFSETS[0] }>(),
    reg::<RCC, { SLEEP_CLOCK_OFFSETS[1] }>(),
    reg::<RCC, { SLEEP_CLOCK_OFFSETS[2] }>(),
    reg::<RCC, { SLEEP_CLOCK_OFFSETS[3] }>(),
    reg::<RCC, { SLEEP_CLOCK_OFFSETS[4] }>(),
    reg::<RCC, { SLEEP_CLOCK_OFFSETS[5] }>(),
    reg::<RCC, { SLEEP_CLOCK_OFFSETS[6] }>(),
    reg::<RCC, { SLEEP_CLOCK_OFFSETS[7] }>(),
];
/// RCC_CR: HSION, HSIRDY, PLL1ON and PLL1RDY (RM0456, section 11.8.1).
const CR_HSION: u32 = 1 << 8;
const CR_HSIRDY: u32 = 1 << 10;
const CR_PLL1ON: u32 = 1 << 24;
const CR_PLL1RDY: u32 = 1 << 25;
/// RCC_AHB1ENR: CRCEN and GTZC1EN (RM0456, section 11.8.29).
const AHB1_CRC: u32 = 1 << 12;
const AHB1_GTZC1: u32 = 1 << 24;
/// RCC_AHB3ENR: PWREN and GTZC2EN (RM0456, section 11.8.32).
const AHB3_PWR: u32 = 1 << 2;
const AHB3_GTZC2: u32 = 1 << 12;
/// RCC_APB1ENR1.TIM2EN (RM0456, section 11.8.33).
const APB1_TIM2: u32 = 1;
/// RCC_APB3ENR.SYSCFGEN (RM0456, section 11.8.36).
const APB3_SYSCFG: u32 = 1 << 1;

/// The power control (RM0456, table 6 and section 10.10.4).
const PWR: usize = 0x5602_0800;
const PWR_VOSR: Register<u32> = reg::<PWR, 0x0C>();
const PWR_SVMCR: Register<u32> = reg::<PWR, 0x10>();
const PWR_SVMSR: Register<u32> = reg::<PWR, 0x3C>();
/// PWR_VOSR.VOS, bits 17:16.
const VOSR_VOS: u32 = 0b11 << 16;

/// The flash interface (RM0456, table 6 and section 7.9).
const FLASH: usize = 0x5002_2000;
const FLASH_ACR: Register<u32> = reg::<FLASH, 0x00>();
const FLASH_ECCR: Register<u32> = reg::<FLASH, 0x30>();
const FLASH_OPTR: Register<u32> = reg::<FLASH, 0x40>();
/// The word that holds FLASH_SIZE, the size of the flash in Kbytes, in bits 15:0 (RM0456, section
/// 76.2). The register crate reads words, and the word is in the read-only system flash.
const FLASH_SIZE_WORD: Register<u32> = reg::<0x0BFA_07A0, 0x00>();
/// FLASH_ACR.LATENCY, bits 3:0.
const ACR_LATENCY: u32 = 0xF;

/// The instruction cache (RM0456, table 6 and section 8.7).
const ICACHE: usize = 0x5003_0400;
const ICACHE_CR: Register<u32> = reg::<ICACHE, 0x00>();
const ICACHE_SR: Register<u32> = reg::<ICACHE, 0x04>();

/// The TZSC of GTZC1 and GTZC2 (RM0456, sections 5.6 and 5.9).
const GTZC1_TZSC: usize = 0x5003_2400;
const GTZC1_TZSC_CR: Register<u32> = reg::<GTZC1_TZSC, 0x00>();
const GTZC1_TZSC_SECCFGR: RegisterArray<u32> =
    RegisterArray::new::<Areas, GTZC1_TZSC, 0x10, 4, 3>();
const GTZC1_TZSC_PRIVCFGR: RegisterArray<u32> =
    RegisterArray::new::<Areas, GTZC1_TZSC, 0x20, 4, 3>();
const GTZC2_TZSC: usize = 0x5602_3000;
const GTZC2_TZSC_CR: Register<u32> = reg::<GTZC2_TZSC, 0x00>();
const GTZC2_TZSC_SECCFGR1: Register<u32> = reg::<GTZC2_TZSC, 0x10>();
const GTZC2_TZSC_PRIVCFGR1: Register<u32> = reg::<GTZC2_TZSC, 0x20>();

/// MPCBB1 to MPCBB3 of GTZC1 at 0x50032C00, 0x50033000 and 0x50033400, in the order of
/// [`MPCBB_RAMS`] (RM0456, table 6 and section 5.8): MPCBBz_CFGLOCKR1 at 0x10, CFGLOCKR2 at 0x14,
/// SECCFGRx from 0x100 and PRIVCFGRx from 0x200, each with 52 entries of 4 bytes.
const MPCBB_CFGLOCKR: [RegisterArray<u32>; 3] = [
    RegisterArray::new::<Areas, 0x5003_2C00, 0x10, 4, 2>(),
    RegisterArray::new::<Areas, 0x5003_3000, 0x10, 4, 2>(),
    RegisterArray::new::<Areas, 0x5003_3400, 0x10, 4, 2>(),
];
const MPCBB_SECCFGR: [RegisterArray<u32>; 3] = [
    RegisterArray::new::<Areas, 0x5003_2C00, 0x100, 4, 52>(),
    RegisterArray::new::<Areas, 0x5003_3000, 0x100, 4, 52>(),
    RegisterArray::new::<Areas, 0x5003_3400, 0x100, 4, 52>(),
];
const MPCBB_PRIVCFGR: [RegisterArray<u32>; 3] = [
    RegisterArray::new::<Areas, 0x5003_2C00, 0x200, 4, 52>(),
    RegisterArray::new::<Areas, 0x5003_3000, 0x200, 4, 52>(),
    RegisterArray::new::<Areas, 0x5003_3400, 0x200, 4, 52>(),
];

/// SYSCFG_CSLCKR (RM0456, section 15.3.5).
const SYSCFG: usize = 0x5600_0400;
const SYSCFG_CSLCKR: Register<u32> = reg::<SYSCFG, 0x10>();

/// EXTI: the trigger selection, the pending registers, the privilege, the port selection and the
/// interrupt mask of the processor, for lines 0 to 15 (RM0456, section 23.6).
const EXTI: usize = 0x5602_2000;
const EXTI_RTSR1: Register<u32> = reg::<EXTI, 0x00>();
const EXTI_FTSR1: Register<u32> = reg::<EXTI, 0x04>();
const EXTI_RPR1: Register<u32> = reg::<EXTI, 0x0C>();
const EXTI_FPR1: Register<u32> = reg::<EXTI, 0x10>();
const EXTI_PRIVCFGR1: Register<u32> = reg::<EXTI, 0x18>();
const EXTI_EXTICR: RegisterArray<u32> = RegisterArray::new::<Areas, EXTI, 0x60, 4, 4>();
const EXTI_IMR1: Register<u32> = reg::<EXTI, 0x80>();

/// TIM2 (RM0456, table 6 and section 55.5).
const TIM2: usize = 0x5000_0000;
const TIM_CR1: Register<u32> = reg::<TIM2, 0x00>();
const TIM_DIER: Register<u32> = reg::<TIM2, 0x0C>();
const TIM_SR: Register<u32> = reg::<TIM2, 0x10>();
const TIM_EGR: Register<u32> = reg::<TIM2, 0x14>();
const TIM_CNT: Register<u32> = reg::<TIM2, 0x24>();
const TIM_PSC: Register<u32> = reg::<TIM2, 0x28>();
const TIM_ARR: Register<u32> = reg::<TIM2, 0x2C>();
const TIM_CCR1: Register<u32> = reg::<TIM2, 0x34>();
const CR1_CEN: u32 = 1;
const EGR_UG: u32 = 1;
const CC1: u32 = 1 << 1;

/// The CRC calculation unit (RM0456, table 6 and section 24.4).
const CRC: usize = 0x5002_3000;
const CRC_DR: Register<u32> = reg::<CRC, 0x00>();
/// CRC_DR as a byte: a right-aligned byte write takes one byte (RM0456, section 24.3.3).
const CRC_DR8: Register<u8> = Register::new::<Areas, CRC, 0x00>();
const CRC_CR: Register<u32> = reg::<CRC, 0x08>();
const CRC_INIT: Register<u32> = reg::<CRC, 0x10>();
const CRC_POL: Register<u32> = reg::<CRC, 0x14>();

/// The base of GPIOA; each port has 0x400 bytes, in the order A to I (RM0456, table 6).
const GPIOA: usize = 0x5202_0000;
/// The stride of the GPIO ports.
const PORT_STRIDE: usize = 0x400;

/// One register of each GPIO port, at `OFFSET` in the port (RM0456, section 13.4).
const fn gpio<const OFFSET: usize>() -> RegisterArray<u32> {
    RegisterArray::new::<Areas, GPIOA, OFFSET, PORT_STRIDE, PORT_COUNT>()
}

const GPIO_MODER: RegisterArray<u32> = gpio::<0x00>();
const GPIO_OTYPER: RegisterArray<u32> = gpio::<0x04>();
const GPIO_OSPEEDR: RegisterArray<u32> = gpio::<0x08>();
const GPIO_PUPDR: RegisterArray<u32> = gpio::<0x0C>();
const GPIO_ODR: RegisterArray<u32> = gpio::<0x14>();
const GPIO_BSRR: RegisterArray<u32> = gpio::<0x18>();
const GPIO_AFRL: RegisterArray<u32> = gpio::<0x20>();
const GPIO_AFRH: RegisterArray<u32> = gpio::<0x24>();
/// The two-bit fields of GPIOx_MODER, GPIOx_OSPEEDR and GPIOx_PUPDR.
const MODE_INPUT: u32 = 0b00;
const MODE_OUTPUT: u32 = 0b01;
const MODE_ALTERNATE: u32 = 0b10;
const SPEED_MEDIUM: u32 = 0b01;
const PULL_UP: u32 = 0b01;

/// Gives the register of the GPIO port of index `port` in `array`, or `None` for an index that is
/// not a port.
fn port_register(array: RegisterArray<u32>, port: u8) -> Option<Register<u32>> {
    array.get(usize::from(port))
}

/// Waits until `(register.read() & mask) == value`, for at most [`READY_POLLS`] reads. Gives false
/// when the status does not come within the bound (SPH-CHIP-U5-006, SPH-CHIP-U5-011).
fn wait_for(register: Register<u32>, mask: u32, value: u32) -> bool {
    for _ in 0..READY_POLLS {
        if register.read() & mask == value {
            return true;
        }
    }
    false
}

/// Sets the two-bit field of `pin` in the register of its port in `array`.
fn field(pin: Pin, array: RegisterArray<u32>, value: u32) {
    let Some(register) = port_register(array, pin.port) else {
        return;
    };
    let shift = pin.number.saturating_mul(2);
    let mask = 0b11_u32.checked_shl(shift).unwrap_or(0);
    let bits = value.checked_shl(shift).unwrap_or(0);
    register.modify(mask, bits);
}

/// Puts each controlled pin of the board in its inactive state: the clock of its port, the level,
/// then the pull, then the output mode, so that the pin never drives the other level
/// (SPH-CHIP-U5-004).
fn pins_inactive(pins: &[ControlledPin]) {
    for controlled in pins {
        RCC_AHB2ENR1.modify(0, port_clock(controlled.pin));
    }
    let _ = RCC_AHB2ENR1.read();
    for controlled in pins {
        let pin = controlled.pin;
        let shift = if controlled.high {
            pin.number
        } else {
            pin.number.saturating_add(16)
        };
        if let Some(bsrr) = port_register(GPIO_BSRR, pin.port) {
            bsrr.write(1_u32.checked_shl(shift).unwrap_or(0));
        }
        field(pin, GPIO_PUPDR, controlled.pull);
        field(pin, GPIO_MODER, MODE_OUTPUT);
    }
}

/// Enables the clock of each peripheral of the tasks and of the GPIO ports of their pins, and no
/// other (SPH-PORT-027). Then gives each pin its alternate function, its output type and its pull,
/// so that the task that owns the peripheral owns no GPIO port (SPH-CHIP-U5-013).
fn configure_task_peripherals(peripherals: &[TaskPeripheral]) {
    let enables = clock_enables(peripherals);
    RCC_AHB2ENR1.modify(0, enables.ahb2);
    RCC_APB1ENR1.modify(0, enables.apb1);
    RCC_APB2ENR.modify(0, enables.apb2);
    let _ = RCC_APB2ENR.read();
    for peripheral in peripherals {
        configure_pins(peripheral);
    }
}

fn configure_pins(peripheral: &TaskPeripheral) {
    for alternate in peripheral.pins {
        let pin = alternate.pin;
        let high = pin.number >= 8;
        let array = if high { GPIO_AFRH } else { GPIO_AFRL };
        let shift = (pin.number & 7).saturating_mul(4);
        let mask = 0xF_u32.checked_shl(shift).unwrap_or(0);
        let bits = alternate.function.field().checked_shl(shift).unwrap_or(0);
        if let Some(register) = port_register(array, pin.port) {
            register.modify(mask, bits);
        }
        let bit = 1_u32.checked_shl(pin.number).unwrap_or(0);
        let open_drain = alternate.output == OutputType::OpenDrain;
        let (cleared, set) = if open_drain { (0, bit) } else { (bit, 0) };
        if let Some(otyper) = port_register(GPIO_OTYPER, pin.port) {
            otyper.modify(cleared, set);
        }
        field(pin, GPIO_OSPEEDR, SPEED_MEDIUM);
        field(pin, GPIO_PUPDR, PULL_UP);
        field(pin, GPIO_MODER, MODE_ALTERNATE);
    }
}

/// Sets the system clock to 160 MHz from PLL1 and HSI16 (SPH-CHIP-U5-006), in the order of RM0456,
/// section 10.5.2, and the kernel clock of USART1 to HSI16 (SPH-CHIP-U5-018). Earlier code can
/// leave PLL1 as the system clock and the EPOD booster on, so the system clock first returns to
/// HSI16, PLL1 stops, and the booster stops: PLL1MBOOST accepts a write only while both are off.
/// Gives false when a ready flag or the read-back of the wait states does not come within its bound;
/// the caller then enters the safe state.
fn configure_clocks() -> bool {
    if !stop_pll1() {
        return false;
    }
    if !raise_voltage() {
        return false;
    }
    switch_to_pll1()
}

/// Starts HSI16, makes it the system clock, and stops PLL1 and the EPOD booster. Gives false when a
/// step does not complete.
fn stop_pll1() -> bool {
    RCC_AHB3ENR.modify(0, AHB3_PWR);
    let _ = RCC_AHB3ENR.read();
    RCC_CR.modify(0, CR_HSION);
    if !wait_for(RCC_CR, CR_HSIRDY, CR_HSIRDY) {
        return false;
    }
    RCC_CFGR1.modify(CFGR1_SW, SW_HSI16);
    if !wait_for(RCC_CFGR1, CFGR1_SWS, SW_HSI16 << 2) {
        return false;
    }
    RCC_CR.modify(CR_PLL1ON, 0);
    if !wait_for(RCC_CR, CR_PLL1RDY, 0) {
        return false;
    }
    PWR_VOSR.modify(VOSR_BOOSTEN, 0);
    wait_for(PWR_VOSR, VOSR_BOOSTRDY, 0)
}

/// Writes the setting of PLL1, sets range 1 with the EPOD booster, and sets the flash wait states for
/// 160 MHz. Gives false when a step does not complete.
fn raise_voltage() -> bool {
    RCC_PLL1CFGR.write(SETTING.pll1cfgr);
    RCC_PLL1DIVR.write(SETTING.pll1divr);
    PWR_VOSR.modify(VOSR_VOS | VOSR_BOOSTEN, VOSR_VOS_RANGE1 | VOSR_BOOSTEN);
    if !wait_for(PWR_VOSR, VOSR_VOSRDY, VOSR_VOSRDY) {
        return false;
    }
    if !wait_for(PWR_VOSR, VOSR_BOOSTRDY, VOSR_BOOSTRDY) {
        return false;
    }
    FLASH_ACR.write(flash_acr(FLASH_ACR.read()));
    wait_for(FLASH_ACR, ACR_LATENCY, SETTING.latency)
}

/// Starts PLL1, makes it the system clock, and gives USART1 and I2C2 HSI16 as their kernel clock.
/// Gives false when a step does not complete.
fn switch_to_pll1() -> bool {
    RCC_CFGR2.write(CFGR2_VALUE);
    RCC_CR.modify(0, CR_PLL1ON);
    if !wait_for(RCC_CR, CR_PLL1RDY, CR_PLL1RDY) {
        return false;
    }
    RCC_CFGR1.modify(CFGR1_SW, SW_PLL1);
    if !wait_for(RCC_CFGR1, CFGR1_SWS, SW_PLL1 << 2) {
        return false;
    }
    RCC_CCIPR1.write(kernel_clocks_on_hsi16(RCC_CCIPR1.read()));
    true
}

/// Writes WAYSEL with the cache disabled, invalidates the cache, waits for the end of the
/// invalidation, and enables the cache (SPH-CHIP-U5-011). Gives false, with the cache disabled, when
/// an invalidation does not end within its bound.
fn enable_icache() -> bool {
    ICACHE_CR.write(CR_DISABLED);
    if !wait_for(ICACHE_SR, SR_BUSYF, 0) {
        return false;
    }
    ICACHE_CR.write(CR_INVALIDATE);
    if !wait_for(ICACHE_SR, SR_BUSYF, 0) {
        return false;
    }
    ICACHE_CR.write(CR_ENABLED);
    true
}

/// Makes the pin of each external interrupt line of a task an input, connects the line to it with
/// its edge, makes it privileged, and unmasks it for the processor; the interrupt controller of the
/// processor stays masked until the owner unmasks it (SPH-CHIP-U5-014).
fn configure_interrupt_lines(lines: &[InterruptLine]) {
    for line in lines {
        // A pin leaves reset in analog mode, which disconnects the input that EXTI reads.
        let pin = Pin {
            port: line.port,
            number: u32::from(line.line),
        };
        RCC_AHB2ENR1.modify(0, port_clock(pin));
        let _ = RCC_AHB2ENR1.read();
        field(pin, GPIO_MODER, MODE_INPUT);
        let (index, shift) = port_selection(line.line);
        let mask = 0xFF_u32.checked_shl(shift).unwrap_or(0);
        let port = wide(line.port).checked_shl(shift).unwrap_or(0);
        if let Some(exticr) = EXTI_EXTICR.get(index) {
            exticr.modify(mask, port);
        }
        let bit = line_bit(line.line);
        if rises(line.edge) {
            EXTI_RTSR1.modify(0, bit);
        }
        if falls(line.edge) {
            EXTI_FTSR1.modify(0, bit);
        }
        EXTI_PRIVCFGR1.modify(0, bit);
        EXTI_RPR1.write(bit);
        EXTI_FPR1.write(bit);
        EXTI_IMR1.modify(0, bit);
    }
}

/// Tells whether a pin of a peripheral or of an interrupt line of a task is a VDDIO2 pin
/// (SPH-CHIP-U5-027).
fn task_uses_vddio2(peripherals: &[TaskPeripheral], lines: &[InterruptLine]) -> bool {
    for peripheral in peripherals {
        for alternate in peripheral.pins {
            if is_vddio2_pin(alternate.pin) {
                return true;
            }
        }
    }
    for line in lines {
        let pin = Pin {
            port: line.port,
            number: u32::from(line.line),
        };
        if is_vddio2_pin(pin) {
            return true;
        }
    }
    false
}

/// Enables the VDDIO2 monitor, waits for VDDIO2RDY for at most [`VDDIO2_POLLS`] reads, and then
/// sets IO2SV, which ends the isolation of PG2 to PG15 (RM0456, section 10.6.3; SPH-CHIP-U5-027).
/// It gives false, and does not set IO2SV, when the supply does not come up within the bound. The
/// clock of PWR is on from the clock setting (SPH-CHIP-U5-006).
fn end_vddio2_isolation() -> bool {
    PWR_SVMCR.modify(0, SVMCR_IO2VMEN);
    let mut ready = false;
    for _ in 0..VDDIO2_POLLS {
        if PWR_SVMSR.read() & SVMSR_VDDIO2RDY != 0 {
            ready = true;
            break;
        }
    }
    if ready {
        PWR_SVMCR.modify(0, SVMCR_IO2SV);
    }
    ready
}

/// Makes each block of SRAM1 to SRAM3 Secure, unprivileged in `task_data` and privileged elsewhere,
/// then locks each super-block (SPH-CHIP-U5-008).
fn configure_blocks(task_data: Area) {
    for (unit, ram) in MPCBB_RAMS.iter().enumerate() {
        let (Some(security), Some(privilege), Some(locks)) = (
            MPCBB_SECCFGR.get(unit),
            MPCBB_PRIVCFGR.get(unit),
            MPCBB_CFGLOCKR.get(unit),
        ) else {
            continue;
        };
        for index in 0..super_blocks(*ram) {
            let Ok(entry) = usize::try_from(index) else {
                continue;
            };
            if let Some(register) = security.get(entry) {
                register.write(SECURE_WORD);
            }
            if let Some(register) = privilege.get(entry) {
                register.write(privilege_word(*ram, index, task_data));
            }
        }
        let (low, high) = lock_words(*ram);
        if let (Some(first), Some(second)) = (locks.get(0), locks.get(1)) {
            first.write(low);
            second.write(high);
        }
    }
}

/// Makes each securable peripheral Secure, privileged unless a task owns it, then locks both TZSC
/// (SPH-CHIP-U5-009).
fn configure_peripheral_security(peripherals: &[TaskPeripheral]) {
    let privilege: TzscBits = tzsc_privilege(peripherals);
    for (index, (secure, privileged)) in SECURABLE.gtzc1.iter().zip(privilege.gtzc1).enumerate() {
        if let (Some(security), Some(privileges)) = (
            GTZC1_TZSC_SECCFGR.get(index),
            GTZC1_TZSC_PRIVCFGR.get(index),
        ) {
            security.write(*secure);
            privileges.write(privileged);
        }
    }
    GTZC2_TZSC_SECCFGR1.write(SECURABLE.gtzc2);
    GTZC2_TZSC_PRIVCFGR1.write(privilege.gtzc2);
    GTZC1_TZSC_CR.write(TZSC_CR_LCK);
    GTZC2_TZSC_CR.write(TZSC_CR_LCK);
}

/// The first code after reset (SPH-CHIP-U5-004, SPH-CHIP-U5-005, SPH-CHIP-U5-022, SPH-CHIP-U5-006,
/// SPH-CHIP-U5-011). `controlled` holds the controlled pins of the board (SPH-BLD-031). The
/// peripherals of the tasks are prepared later, when the shim core boots (SPH-PORT-063).
pub fn reset<P: Processor>(controlled: &[ControlledPin]) {
    let mut steps = TargetReset::<P> {
        controlled,
        processor: PhantomData,
    };
    reset_sequence(&mut steps);
}

/// The register access of each step of the reset handler, in the order of [`reset_sequence`].
struct TargetReset<'board, P: Processor> {
    controlled: &'board [ControlledPin],
    processor: PhantomData<P>,
}

impl<P: Processor> ResetSteps for TargetReset<'_, P> {
    fn pins_inactive(&mut self) {
        pins_inactive(self.controlled);
    }

    fn use_kernel_vectors(&mut self) {
        P::use_kernel_vectors();
    }

    /// Reads CPUID and DBGMCU_IDCODE (SPH-CHIP-U5-022, RM0456 section 75.12.4).
    fn identity_holds(&mut self) -> bool {
        is_stm32u575_585(P::identity(), IDCODE.read())
    }

    /// Halts with the controlled pins inactive. No peripheral of a task has a clock yet, so no
    /// output is to stop. No task region holds a secret before the first task, so no region is
    /// cleared (SPH-PORT-100).
    fn enter_safe_state(&mut self) {
        enter_safe_state(self.controlled, &[], &[])
    }

    fn restore_sleep_clocks(&mut self) {
        for register in RCC_SMENR {
            register.write(SLEEP_CLOCKS_RESET);
        }
    }

    fn configure_clocks(&mut self) -> bool {
        configure_clocks()
    }

    fn enable_icache(&mut self) -> bool {
        enable_icache()
    }
}

/// The start-up test of the chip layer, after [`reset`] and before the reset code copies the kernel
/// data (SPH-STK-054): March C- over each word of SRAM1 to SRAM3, with the stack of the reset handler
/// at `stack_top` (SPH-CHIP-U5-023, SPH-PORT-085). `K` continues the reset, or commands the safe
/// state on a failure.
pub fn start_up<P: Processor, K: AfterRamTest>(stack_top: u32) -> ! {
    start_up_ram_test::<P, U5Ram, K>(stack_top)
}

/// The RAM of the start-up test: 32-bit words of SRAM1 to SRAM3.
struct U5Ram;

impl RamPlan for U5Ram {
    fn test(pass: RamPass, window: Ram) -> Result<(), RamFault> {
        test_rams(&TESTED_RAM, window, pass, &mut Word32)
    }
}

/// The 32-bit access of a word of the tested RAM.
struct Word32;

impl RamAccess for Word32 {
    const WIDTH: u32 = 4;
    const ONES: u64 = 0xFFFF_FFFF;

    fn write(&mut self, address: u32, ones: bool) {
        let value = if ones { u32::MAX } else { 0 };
        // SAFETY: the start-up test gives an aligned word of SRAM1 to SRAM3, which the chip maps and
        // whose clock the memory preparation set. No Rust value lives in the word: the kernel data
        // is not yet copied, and the stack of the test is outside the part that the pass tests.
        unsafe { ram_word(address).write_volatile(value) }
    }

    fn read(&mut self, address: u32) -> u64 {
        // SAFETY: as for `write`.
        u64::from(unsafe { ram_word(address).read_volatile() })
    }
}

/// The word of the tested RAM at `address`.
fn ram_word(address: u32) -> *mut u32 {
    core::ptr::with_exposed_provenance_mut(usize::try_from(address).unwrap_or(0))
}

/// Stops each peripheral that the board names for the safe state, when its clock runs. A peripheral
/// with no clock generates no signal (SPH-CHIP-U5-020).
fn stop_outputs(stops: &[Stop]) {
    for stop in stops {
        let (enable, bit) = stop.clock;
        if enable.read() & bit == 0 {
            continue;
        }
        for write in stop.writes {
            write.register.modify(write.clear, write.set);
        }
    }
}

/// Writes zero to one byte of a secret region in the safe state (SPH-PORT-100).
fn zero_secret_byte(address: u32) {
    let byte = core::ptr::with_exposed_provenance_mut::<u8>(usize::try_from(address).unwrap_or(0));
    // SAFETY: the address is in a secret region of the image table, which `secret_region_valid`
    // accepted: writable task memory, no device, no shared buffer, not past the end of the address
    // space. No task runs in the safe state, and no Rust reference points into task memory.
    unsafe { byte.write_volatile(0) }
}

/// The steps of the safe state of the STM32U5: the controlled pins inactive and the named
/// peripherals stopped, then the secret regions zero (SPH-PORT-100).
struct ChipSafeState<'board> {
    controlled: &'board [ControlledPin],
    stops: &'board [Stop],
}

impl SafeStateSteps for ChipSafeState<'_> {
    fn outputs_inactive(&mut self) {
        pins_inactive(self.controlled);
        stop_outputs(self.stops);
    }

    fn zero_byte(&mut self, address: u32) {
        zero_secret_byte(address);
    }
}

/// The safe state (SPH-CHIP-U5-020): the controlled pins of the board inactive, the peripherals that
/// the board names stopped, each byte of each region of `secrets` zero (SPH-PORT-100), then a halt.
/// A debug build halts too, so that the on-board debug probe reads the state (SPH-PORT-071). The
/// caller disables interrupts first.
pub fn enter_safe_state(
    controlled: &[ControlledPin],
    stops: &[Stop],
    secrets: &[RegionEntry],
) -> ! {
    apply_safe_state(&mut ChipSafeState { controlled, stops }, secrets);
    // HA-ALLOW(HA-BOUNDED-LOOP): the safe state does not end; a reset of the processor ends it.
    loop {
        core::hint::spin_loop();
    }
}

/// Reads a value of type `T` from the flash at `address`. A `usize` holds each `u32` on the target,
/// so the conversion does not fail.
fn read_flash<T: Copy>(address: u32) -> T {
    let flash = usize::try_from(address).unwrap_or(FLASH_ORIGIN);
    let pointer = core::ptr::with_exposed_provenance::<T>(flash);
    // SAFETY: the caller gives an address in the flash of the chip, which `in_flash` accepted, aligned
    // for `T`. The flash holds no Rust value that changes while the kernel runs, and a read of it has
    // no side effect.
    unsafe { pointer.read_volatile() }
}

/// The first address of the flash at its Secure alias, as a `usize`.
const FLASH_ORIGIN: usize = 0x0C00_0000;

/// Computes the CRC-32C of the `length` bytes of flash from `start` with the CRC unit, or gives
/// `None` for a range that is empty or not in the flash (SPH-CHIP-U5-025). The unit is set for each
/// range: the polynomial, CRC_CR, then CRC_INIT, which loads CRC_DR. The bytes up to the first word
/// boundary and after the last one are byte writes, the rest word writes; the read of CRC_DR after
/// the last write gives the result (RM0456, section 24.3.3).
fn crc_unit_crc32c(start: u32, length: u32) -> Option<u32> {
    if !in_flash(start, length) {
        return None;
    }
    RCC_AHB1ENR.modify(0, AHB1_CRC);
    let _ = RCC_AHB1ENR.read();
    CRC_POL.write(CRC_POLYNOMIAL);
    CRC_CR.write(CR_VALUE);
    CRC_INIT.write(CRC_INITIAL);
    let writes = unit_writes(start, length);
    let mut address = start;
    for _ in 0..writes.head {
        CRC_DR8.write(read_flash::<u8>(address));
        address = address.wrapping_add(1);
    }
    for _ in 0..writes.words {
        CRC_DR.write(data_word(read_flash::<u32>(address)));
        address = address.wrapping_add(4);
    }
    for _ in 0..writes.tail {
        CRC_DR8.write(read_flash::<u8>(address));
        address = address.wrapping_add(1);
    }
    Some(finish(CRC_DR.read()))
}

/// The peripherals of the tasks, and the indices of those that a restart of each task resets
/// (SPH-SUP-011).
#[derive(Clone, Copy, Debug)]
pub struct Restarts {
    /// The peripherals that the manifest gives to the tasks.
    pub peripherals: &'static [TaskPeripheral],
    /// For each task, the indices into `peripherals` that its restart resets.
    pub resets: &'static [&'static [u8]],
    /// For each entry of `peripherals`, the pins that its owner holds (SPH-BLD-026).
    pub held: &'static [u64],
}

/// The registers of one GPIO port that the pin restore reads and writes.
struct Port {
    moder: Register<u32>,
    otyper: Register<u32>,
    ospeedr: Register<u32>,
    pupdr: Register<u32>,
    odr: Register<u32>,
    bsrr: Register<u32>,
    afrl: Register<u32>,
    afrh: Register<u32>,
}

/// Gives the registers of the GPIO port of index `index`, or `None` for an index that is not a
/// port.
fn port_at(index: u8) -> Option<Port> {
    let (Some(moder), Some(otyper), Some(ospeedr), Some(pupdr)) = (
        port_register(GPIO_MODER, index),
        port_register(GPIO_OTYPER, index),
        port_register(GPIO_OSPEEDR, index),
        port_register(GPIO_PUPDR, index),
    ) else {
        return None;
    };
    let (Some(odr), Some(bsrr), Some(afrl), Some(afrh)) = (
        port_register(GPIO_ODR, index),
        port_register(GPIO_BSRR, index),
        port_register(GPIO_AFRL, index),
        port_register(GPIO_AFRH, index),
    ) else {
        return None;
    };
    Some(Port {
        moder,
        otyper,
        ospeedr,
        pupdr,
        odr,
        bsrr,
        afrl,
        afrh,
    })
}

/// Reads the pin configuration of a GPIO port.
fn read_port(port: &Port) -> PortState {
    PortState {
        moder: port.moder.read(),
        otyper: port.otyper.read(),
        ospeedr: port.ospeedr.read(),
        pupdr: port.pupdr.read(),
        odr: port.odr.read(),
        afrl: port.afrl.read(),
        afrh: port.afrh.read(),
    }
}

/// Records the pin configuration of each GPIO port of a task, after the preparation set the pins
/// of the peripherals (SPH-CHIP-U5-016).
fn record_ports(peripherals: &[TaskPeripheral]) -> [PortState; PORT_COUNT] {
    let mut ports = [PortState::default(); PORT_COUNT];
    for peripheral in peripherals {
        let Some(index) = peripheral.gpio else {
            continue;
        };
        let (Some(port), Some(state)) = (port_at(index), ports.get_mut(usize::from(index))) else {
            continue;
        };
        *state = read_port(&port);
    }
    ports
}

/// Writes the recorded configuration of the pins in `held` of a GPIO port, and keeps each field of
/// the other pins (SPH-CHIP-U5-016). The output level goes through GPIOx_BSRR.
fn restore_port(port: &Port, saved: &PortState, held: u16) {
    let state = restored(saved, &read_port(port), held);
    port.bsrr.write(level_word(saved.odr, held));
    port.otyper.write(state.otyper);
    port.ospeedr.write(state.ospeedr);
    port.pupdr.write(state.pupdr);
    port.afrl.write(state.afrl);
    port.afrh.write(state.afrh);
    port.moder.write(state.moder);
}

/// Pulses the reset bits of a peripheral, then sets its clock and its pins again (SPH-CHIP-U5-016).
fn reset_peripheral(peripheral: &TaskPeripheral) {
    let bits = reset_bits(peripheral);
    RCC_AHB2RSTR1.modify(0, bits.ahb2);
    RCC_APB1RSTR1.modify(0, bits.apb1);
    RCC_APB2RSTR.modify(0, bits.apb2);
    let _ = RCC_APB2RSTR.read();
    RCC_AHB2RSTR1.modify(bits.ahb2, 0);
    RCC_APB1RSTR1.modify(bits.apb1, 0);
    RCC_APB2RSTR.modify(bits.apb2, 0);
    configure_task_peripherals(core::slice::from_ref(peripheral));
}

/// The controlled pins of the board and the peripherals that its safe state stops (SPH-BLD-031).
#[derive(Clone, Copy, Debug)]
pub struct SafeOutputs {
    /// The controlled pins, with their inactive states.
    pub controlled: &'static [ControlledPin],
    /// The peripherals that the safe state stops.
    pub stops: &'static [Stop],
}

/// The chip layer of the STM32U5, with the processor operations `P` of the architecture layer
/// (SPH-PORT-065).
pub struct Stm32u5<P: Processor> {
    clock: Clock,
    lines: &'static [InterruptLine],
    restarts: Restarts,
    ports: [PortState; PORT_COUNT],
    safe: SafeOutputs,
    task_data: Area,
    processor: PhantomData<P>,
}

impl<P: Processor> Stm32u5<P> {
    /// Starts TIM2 at 1 MHz with no interrupt source. The shim core asks the architecture layer to
    /// enable the alarm interrupt at the priority of each trap (SPH-SHIM-046), and the image table
    /// holds no record of it, so the shim core never masks it. `task_data` is the task data area of
    /// the family, whose blocks become unprivileged (SPH-CHIP-U5-008).
    pub fn start(
        lines: &'static [InterruptLine],
        restarts: Restarts,
        safe: SafeOutputs,
        task_data: Area,
    ) -> Stm32u5<P> {
        RCC_APB1ENR1.modify(0, APB1_TIM2);
        let _ = RCC_APB1ENR1.read();
        TIM_CR1.write(0);
        TIM_DIER.write(0);
        TIM_PSC.write(TIMER_PRESCALER);
        TIM_ARR.write(u32::MAX);
        TIM_EGR.write(EGR_UG);
        TIM_SR.write(0);
        TIM_CR1.write(CR1_CEN);
        Stm32u5 {
            clock: Clock::start(TIM_CNT.read()),
            lines,
            restarts,
            ports: [PortState::default(); PORT_COUNT],
            safe,
            task_data,
            processor: PhantomData,
        }
    }
}

impl<P: Processor> Chip for Stm32u5<P> {
    const SELF_TEST_STEPS: &'static [SelfTestStep] = &SELF_TEST_STEPS;
    const SAFETY_MECHANISMS: &'static [Mechanism] = &SAFETY_MECHANISMS;
    const TASK_PERIPHERAL_AREAS: &'static [Area] = &crate::peripherals::TASK_PERIPHERAL_AREAS;
    const SAFETY_TASK_AREAS: &'static [Area] = &crate::peripherals::SAFETY_TASK_AREAS;
    const READ_ONLY_AREAS: &'static [Area] = &crate::peripherals::READ_ONLY_AREAS;

    /// Runs the step of the corrected errors of the flash: it reads FLASH_ECCR, clears ECCC with a
    /// write of ECCC alone, and passes when ECCC was clear (SPH-CHIP-U5-024, SPH-PORT-087).
    fn run_chip_step(&mut self, step: u8) -> bool {
        if step != FLASH_ERRORS_STEP {
            return false;
        }
        let eccr = FLASH_ECCR.read();
        FLASH_ECCR.write(eccc_clear(eccr));
        no_corrected_error(eccr)
    }

    /// Reads FLASH_ECCR, clears ECCD and ECCC, invalidates the instruction cache, and gives the
    /// address of a recorded double error of the flash ECC with the bank layout of FLASH_OPTR
    /// (SPH-PORT-108, SPH-CHIP-U5-024). RM0456, section 7.3.2, requires the clean of the cache in
    /// the handler of a double error: a line that the cache filled from the failing quad-word would
    /// give the data again with no new error.
    fn nmi_report(&mut self) -> Option<u32> {
        let eccr = FLASH_ECCR.read();
        let address = report_address(
            eccr,
            FLASH_OPTR.read(),
            flash_size_of(FLASH_SIZE_WORD.read()),
            RCC_CIFR.read(),
        );
        FLASH_ECCR.write(eccr_clear(eccr));
        ICACHE_CR.modify(0, CR_CACHEINV);
        if !wait_for(ICACHE_SR, SR_BUSYF, 0) {
            return None;
        }
        address
    }

    fn alarm_irq(&self) -> u8 {
        ALARM_IRQ
    }

    /// Ends the isolation of the VDDIO2 pins when a task uses one, and enters the safe state when
    /// VDDIO2 does not come up (SPH-CHIP-U5-027). Prepares the clocks and pins of each peripheral
    /// and each external interrupt line of the tasks (SPH-PORT-063, SPH-CHIP-U5-013,
    /// SPH-CHIP-U5-014), records the pins of each GPIO port of
    /// a task, then sets and locks the attributes of the SRAM blocks and of the peripherals and the
    /// Secure configuration (SPH-CHIP-U5-008, SPH-CHIP-U5-009, SPH-CHIP-U5-010). The chip layer
    /// claims no DMA isolation (SPH-CHIP-U5-019), so the region records add nothing.
    fn prepare_peripherals(&mut self, _regions: &[RegionEntry]) {
        RCC_AHB1ENR.modify(0, AHB1_GTZC1);
        RCC_AHB3ENR.modify(0, AHB3_GTZC2);
        RCC_APB3ENR.modify(0, APB3_SYSCFG);
        let _ = RCC_APB3ENR.read();
        if task_uses_vddio2(self.restarts.peripherals, self.lines) && !end_vddio2_isolation() {
            enter_safe_state(self.safe.controlled, self.safe.stops, &[]);
        }
        configure_task_peripherals(self.restarts.peripherals);
        configure_interrupt_lines(self.lines);
        // The pin restore puts back the state that this step gave each pin (SPH-CHIP-U5-016), so
        // the record comes after the pins are set.
        self.ports = record_ports(self.restarts.peripherals);
        configure_blocks(self.task_data);
        configure_peripheral_security(self.restarts.peripherals);
        // The architecture layer wrote the SAU and VTOR_S before the first trap, so the lock comes
        // after each of their writes.
        SYSCFG_CSLCKR.write(CSLCKR_VALUE);
    }

    /// The STM32U5 runs the system on its one Cortex-M33 core.
    fn core(&self) -> u8 {
        0
    }

    fn now_us(&mut self) -> u64 {
        self.clock.update(TIM_CNT.read())
    }

    /// Reads the 96-bit unique device ID (SPH-CHIP-U5-021).
    fn device_id(&mut self) -> Option<DeviceId> {
        let [low, middle, high] = UID_WORDS;
        device_id_of([low.read(), middle.read(), high.read()])
    }

    fn set_alarm(&mut self, at_us: Option<u64>) {
        TIM_DIER.write(0);
        TIM_SR.write(!CC1);
        // An alarm interrupt that is already pending arrives as an early alarm, which the shim core
        // sets again (SPH-SHIM-014), so the chip layer clears no pending bit of the processor.
        let Some(at_us) = at_us else {
            return;
        };
        let count = TIM_CNT.read();
        let now = self.clock.update(count);
        let (compare, delta) = alarm_compare(count, now, at_us);
        TIM_CCR1.write(compare);
        TIM_DIER.write(CC1);
        // A compare value that the counter passed before the write fires at once.
        let passed = TIM_CNT.read().wrapping_sub(count) >= delta;
        if passed {
            TIM_EGR.write(CC1);
        }
    }

    fn enter_safe_state(&mut self, secrets: &[RegionEntry]) {
        enter_safe_state(self.safe.controlled, self.safe.stops, secrets)
    }

    /// Computes the CRC-32C of a range of the flash with the CRC unit (SPH-PORT-101,
    /// SPH-CHIP-U5-025).
    fn crc32c_of(&mut self, start: u32, length: u32) -> Option<u32> {
        crc_unit_crc32c(start, length)
    }

    /// Clears the pending state of the external interrupt line on `irq`, and of no other line
    /// (SPH-SHIM-027, SPH-CHIP-U5-014).
    fn acknowledge(&mut self, irq: u8) {
        let bits = pending_bits(self.lines, irq);
        if bits == 0 {
            return;
        }
        EXTI_RPR1.write(bits);
        EXTI_FPR1.write(bits);
    }

    /// Resets each peripheral that a restart of `task` resets, and sets its clock and its pins
    /// again. For a GPIO port it puts back only the pins that the task holds (SPH-SUP-011,
    /// SPH-CHIP-U5-016).
    fn reset_peripherals(&mut self, task: TaskIndex) {
        let Some(indices) = self.restarts.resets.get(task.as_usize()) else {
            return;
        };
        for index in indices.iter() {
            let index = usize::from(*index);
            let Some(peripheral) = self.restarts.peripherals.get(index) else {
                continue;
            };
            let Some(port) = peripheral.gpio else {
                reset_peripheral(peripheral);
                continue;
            };
            // A port of the chip has 16 pins, so the held pins are the low 16 bits (SPH-BLD-033).
            let held = self.restarts.held.get(index).copied().unwrap_or(0);
            let held = u16::try_from(held & u64::from(u16::MAX)).unwrap_or(0);
            let (Some(registers), Some(saved)) = (port_at(port), self.ports.get(usize::from(port)))
            else {
                continue;
            };
            restore_port(&registers, saved, held);
        }
    }
}
