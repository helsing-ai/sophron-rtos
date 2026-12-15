// @relation(SPH-PORT-112, SPH-PORT-114, SPH-CHIP-H7-002, SPH-CHIP-H7-008, SPH-CHIP-H7-007, SPH-CHIP-H7-009, SPH-CHIP-H7-003, SPH-CHIP-H7-004, SPH-CHIP-H7-006, SPH-CHIP-H7-010, SPH-CHIP-H7-005, SPH-CHIP-H7-011, SPH-CHIP-H7-013, SPH-PORT-027, SPH-SHIM-027, SPH-SUP-010, SPH-SUP-011, SPH-CHIP-H7-015, SPH-CHIP-H7-014, SPH-PORT-059, SPH-PORT-061, SPH-PORT-060, SPH-PORT-065, SPH-CHIP-H7-018, SPH-PORT-071, SPH-CHIP-H7-031, SPH-CHIP-H7-026, SPH-CHIP-H7-027, SPH-CHIP-H7-029, SPH-CHIP-H7-040, SPH-CHIP-H7-041, SPH-CHIP-H7-042, SPH-PORT-096, SPH-PORT-097, SPH-PORT-098, SPH-PORT-091, SPH-PORT-100, SPH-PORT-085, SPH-STK-054, SPH-CHIP-H7-047, SPH-PORT-099, SPH-CHIP-H7-046, SPH-CHIP-H7-045, SPH-PORT-101, SPH-CHIP-H7-043, SPH-CHIP-H7-044, SPH-PORT-087, SPH-SHIM-063, SPH-CHIP-H7-051, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The register access of the chip layer for the STM32H7x3. Each address is from RM0433 and PM0253,
//! and each register is a constant that the compiler checks (SPH-PORT-096).

use crate::clock::{ALARM_IRQ, Clock, alarm_compare};
use crate::clocks::{Oscillator, TIMER_PRESCALER, setting};
use crate::controlled::{ControlledPin, Stop};
use crate::crc_unit::{
    CR_VALUE, CRC_INITIAL, CRC_POLYNOMIAL, data_word, finish, in_flash, unit_writes,
};
use crate::device_id::{UID_WORDS, device_id_of};
use crate::identity::{DBGMCU_BASE, is_stm32h74x, with_debug_clocks};
use crate::lines::{Edge, InterruptLine, is_line_irq, line_bit, port_selection};
use crate::mechanisms::SAFETY_MECHANISMS;
use crate::memory_errors::{
    ErrorReport, FAULT_IRQS, FLASH_BANK2, FLASH_CCR, FLASH_CR, FLASH_DBECCERR, FLASH_KEYR,
    FLASH_KEYS, FLASH_LOCK, FLASH_SNECCERR, FLASH_SR, FaultSource, RAMECC_DOUBLE, RAMECC_IER_VALUE,
    RAMECC_MCR_VALUE, RAMECC_SEDCF, RAMECC_UNITS, fault_source, flash_ecc_holds, flash_report,
    monitor_cr_offset, monitor_sr_offset, no_corrected_error, ramecc_clear, ramecc_monitor_holds,
    ramecc_report, ramecc_unit_holds, with_flash_ecc_interrupts,
};
use crate::peripherals::{
    TaskPeripheral, clock_enables, needs_ethernet, needs_usb, port_clock, reset_bits,
    rmii_selection, usb_sleep_clocks, usb_supply,
};
use crate::pins::{OutputType, PORT_COUNT, Pin, wide};
use crate::ram::{TESTED_DOUBLES, TESTED_WORDS};
use crate::registers::{Areas, RCC, reg};
use crate::reset::{
    ResetSteps, SLEEP_CLOCKS, SLEEP_CLOCKS_OFFSET, clock_security_holds, debug_in_sleep,
    reset_sequence, with_clock_security,
};
use crate::restore::{PortState, level_word, restored};
use crate::safe::{DFU_REQUEST, SafeState, safe_state};
use crate::selftest::{FLASH_ERRORS_STEP, RAM_ERRORS_STEP, SELF_TEST_STEPS};
use core::marker::PhantomData;
use hs_sophron_register::{Register, RegisterArray};
use hs_sophron_shim_core::{
    AfterRamTest, Area, Chip, Mechanism, Processor, Ram, RamAccess, RamFault, RamPass, RamPlan,
    SafeStateSteps, SelfTestStep, apply_safe_state, start_up_ram_test, test_rams,
};
use hs_sophron_table::RegionEntry;
use hs_sophron_task::{DeviceId, TaskIndex};

/// The request word in DTCM, below the kernel data. A reset keeps DTCM (SPH-CHIP-H7-009).
const REQUEST: Register<u32> = reg::<0x2000_0000, 0>();
/// The stack pointer and the reset vector of the ROM bootloader.
const ROM_STACK: Register<u32> = reg::<0x1FF0_9800, 0>();
const ROM_ENTRY: Register<u32> = reg::<0x1FF0_9800, 4>();
/// DBGMCU_IDC and DBGMCU_CR at their processor address (RM0433, section 60.5.8).
const DBGMCU_IDC: Register<u32> = reg::<DBGMCU_BASE, 0x00>();
const DBGMCU_CR: Register<u32> = reg::<DBGMCU_BASE, 0x04>();

const RCC_CR: Register<u32> = reg::<RCC, 0x00>();
const RCC_CFGR: Register<u32> = reg::<RCC, 0x10>();
const RCC_D1CFGR: Register<u32> = reg::<RCC, 0x18>();
const RCC_D2CFGR: Register<u32> = reg::<RCC, 0x1C>();
const RCC_D3CFGR: Register<u32> = reg::<RCC, 0x20>();
const RCC_PLLCKSELR: Register<u32> = reg::<RCC, 0x28>();
const RCC_PLLCFGR: Register<u32> = reg::<RCC, 0x2C>();
const RCC_PLL1DIVR: Register<u32> = reg::<RCC, 0x30>();
const RCC_D1CCIPR: Register<u32> = reg::<RCC, 0x4C>();
const RCC_D2CCIP1R: Register<u32> = reg::<RCC, 0x50>();
const RCC_D2CCIP2R: Register<u32> = reg::<RCC, 0x54>();
const RCC_D3CCIPR: Register<u32> = reg::<RCC, 0x58>();
const RCC_AHB1RSTR: Register<u32> = reg::<RCC, 0x80>();
const RCC_AHB3RSTR: Register<u32> = reg::<RCC, 0x7C>();
const RCC_AHB3ENR: Register<u32> = reg::<RCC, 0xD4>();
const RCC_AHB4RSTR: Register<u32> = reg::<RCC, 0x88>();
const RCC_APB1LRSTR: Register<u32> = reg::<RCC, 0x90>();
const RCC_APB1HRSTR: Register<u32> = reg::<RCC, 0x94>();
const RCC_APB2RSTR: Register<u32> = reg::<RCC, 0x98>();
const RCC_APB4RSTR: Register<u32> = reg::<RCC, 0x9C>();
const RCC_AHB1ENR: Register<u32> = reg::<RCC, 0xD8>();
const RCC_AHB4ENR: Register<u32> = reg::<RCC, 0xE0>();
const RCC_APB1LENR: Register<u32> = reg::<RCC, 0xE8>();
const RCC_APB1HENR: Register<u32> = reg::<RCC, 0xEC>();
const RCC_APB2ENR: Register<u32> = reg::<RCC, 0xF0>();
const RCC_APB4ENR: Register<u32> = reg::<RCC, 0xF4>();
const RCC_AHB1LPENR: Register<u32> = reg::<RCC, 0x100>();
/// The sleep clock registers of the processor, RCC_AHB3LPENR to RCC_APB4LPENR (SPH-CHIP-H7-052).
const RCC_LPENR: RegisterArray<u32> =
    RegisterArray::new::<Areas, RCC, SLEEP_CLOCKS_OFFSET, 4, { SLEEP_CLOCKS.len() }>();
const CR_HSEON: u32 = 1 << 16;
const CR_HSERDY: u32 = 1 << 17;
const CR_HSEBYP: u32 = 1 << 18;
const CR_PLL1ON: u32 = 1 << 24;
const CR_PLL1RDY: u32 = 1 << 25;
const CR_HSIDIV: u32 = 0b11 << 3;
const CR_HSIDIVF: u32 = 1 << 5;
/// PLL2ON and PLL3ON, with their ready flags.
const CR_PLL23ON: u32 = (1 << 26) | (1 << 28);
const CR_PLL23RDY: u32 = (1 << 27) | (1 << 29);
const CFGR_SW: u32 = 0b111;
const CFGR_SWS: u32 = 0b111 << 3;
const CFGR_SW_PLL1: u32 = 0b011;
const D2CCIP2R_USART: u32 = 0b111;
const D1CCIPR_PER: u32 = 0b11 << 28;
const D2CCIP1R_SPI123: u32 = 0b111 << 12;
const D2CCIP1R_FDCAN: u32 = 0b11 << 28;
const D2CCIP2R_I2C123: u32 = 0b11 << 12;
const D3CCIPR_I2C4: u32 = 0b11 << 8;
/// RCC_D2CCIP2R.USBSEL: the kernel clock of the USB peripherals, and its value for HSI48.
const D2CCIP2R_USBSEL: u32 = 0b11 << 20;
const D2CCIP2R_USBSEL_HSI48: u32 = 0b11 << 20;
/// RCC_CR.HSI48ON and RCC_CR.HSI48RDY.
const CR_HSI48ON: u32 = 1 << 12;
const CR_HSI48RDY: u32 = 1 << 13;
/// RCC_APB1HENR.CRSEN: the clock of the clock recovery system.
const APB1H_CRS: u32 = 1 << 1;
/// The clock recovery system, which trims HSI48 against the USB start-of-frame (RM0433 section 9).
const CRS: usize = 0x4000_8400;
const CRS_CR: Register<u32> = reg::<CRS, 0x00>();
const CRS_CFGR: Register<u32> = reg::<CRS, 0x04>();
/// CRS_CR.CEN and CRS_CR.AUTOTRIMEN.
const CRS_CR_CEN: u32 = 1 << 5;
const CRS_CR_AUTOTRIMEN: u32 = 1 << 6;
/// CRS_CFGR.SYNCSRC: the source of the synchronisation, and its value for the start-of-frame of
/// USB2. The reset value is the start-of-frame of USB1.
const CRS_CFGR_SYNCSRC: u32 = 0b11 << 28;
const CRS_CFGR_SYNCSRC_USB2: u32 = 0b00 << 28;
/// PWR_CR3.USB33RDY: the USB transceiver supply is valid.
const CR3_USB33RDY: u32 = 1 << 26;
/// The largest number of reads in a wait for the USB clock or supply, or for the compensation cell. A
/// part that does not set its ready flag within it has no such function, and the task that owns the
/// peripheral finds it dead (SPH-CHIP-H7-015, SPH-CHIP-H7-029).
const USB_READY_POLLS: u32 = 1_000_000;
const APB1L_TIM2: u32 = 1;
/// RCC_AHB4ENR.CRCEN: the clock of the CRC unit (RM0433, section 8.7.43).
const AHB4_CRC: u32 = 1 << 19;

/// The general CRC calculation unit (RM0433, table 8 and section 21.4).
const CRC: usize = 0x5802_4C00;
const CRC_DR: Register<u32> = reg::<CRC, 0x00>();
/// CRC_DR as a byte: a right-aligned byte write takes one byte (RM0433, section 21.3.3).
const CRC_DR8: Register<u8> = Register::new::<Areas, CRC, 0x00>();
const CRC_CR: Register<u32> = reg::<CRC, 0x08>();
const CRC_INIT: Register<u32> = reg::<CRC, 0x10>();
const CRC_POL: Register<u32> = reg::<CRC, 0x14>();

const APB4_SYSCFG: u32 = 1 << 1;

/// EXTI: the rising and falling trigger selection, the interrupt mask of the processor and its
/// pending register, for lines 0 to 21 (RM0433 section 20.6).
const EXTI: usize = 0x5800_0000;
const EXTI_RTSR1: Register<u32> = reg::<EXTI, 0x00>();
const EXTI_FTSR1: Register<u32> = reg::<EXTI, 0x04>();
const EXTI_CPUIMR1: Register<u32> = reg::<EXTI, 0x80>();
const EXTI_CPUPR1: Register<u32> = reg::<EXTI, 0x88>();
/// SYSCFG: the selection of the port of each line (RM0433 section 12.3).
const SYSCFG: usize = 0x5800_0400;
/// SYSCFG_PMCR: the interface of the Ethernet MAC (RM0433 section 12.3.1).
const SYSCFG_PMCR: Register<u32> = reg::<SYSCFG, 0x04>();
/// SYSCFG_CCCSR: the I/O compensation cell, with its enable bit and its ready flag (RM0433 section
/// 12.3.7).
const SYSCFG_CCCSR: Register<u32> = reg::<SYSCFG, 0x20>();
const CCCSR_EN: u32 = 1;
const CCCSR_READY: u32 = 1 << 8;
/// RCC_CR.CSION and RCC_CR.CSIRDY: the CSI oscillator, which the compensation cell needs.
const CR_CSION: u32 = 1 << 7;
const CR_CSIRDY: u32 = 1 << 8;

const PWR: usize = 0x5802_4800;
const PWR_CSR1: Register<u32> = reg::<PWR, 0x04>();
const PWR_CR3: Register<u32> = reg::<PWR, 0x0C>();
/// PWR_CR3: the LDO regulator supplies the core (SCUEN, LDOEN, no BYPASS). The register can be
/// written one time after a power-on reset; the voltage scale cannot change before it is.
const CR3_LDO: u32 = (1 << 2) | (1 << 1);
const PWR_D3CR: Register<u32> = reg::<PWR, 0x18>();
const CSR1_ACTVOSRDY: u32 = 1 << 13;
const D3CR_VOS_SCALE1: u32 = 0b11 << 14;
const D3CR_VOSRDY: u32 = 1 << 13;
const SYSCFG_PWRCR: Register<u32> = reg::<SYSCFG, 0x2C>();
const PWRCR_ODEN: u32 = 1;
/// The flash interface (RM0433, table 8 and section 4.9).
const FLASH: usize = 0x5200_2000;
const FLASH_ACR: Register<u32> = reg::<FLASH, 0x00>();
/// FLASH_KEYRx, FLASH_CRx, FLASH_SRx and FLASH_CCRx of bank 1 and bank 2 (RM0433, table 20).
const FLASH_KEYRS: RegisterArray<u32> =
    RegisterArray::new::<Areas, FLASH, FLASH_KEYR, FLASH_BANK2, 2>();
const FLASH_CRS: RegisterArray<u32> =
    RegisterArray::new::<Areas, FLASH, FLASH_CR, FLASH_BANK2, 2>();
const FLASH_SRS: RegisterArray<u32> =
    RegisterArray::new::<Areas, FLASH, FLASH_SR, FLASH_BANK2, 2>();
const FLASH_CCRS: RegisterArray<u32> =
    RegisterArray::new::<Areas, FLASH, FLASH_CCR, FLASH_BANK2, 2>();
const ACR_LATENCY_AND_DELAY: u32 = 0x3F;

const TIM2: usize = 0x4000_0000;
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

/// The base of GPIOA; each port has 0x400 bytes, in the order A to K (RM0433 table 8).
const GPIOA: usize = 0x5802_0000;
/// The stride of the GPIO ports.
const PORT_STRIDE: usize = 0x400;

/// One register of each GPIO port, at `OFFSET` in the port (RM0433 section 11.4).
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
/// SYSCFG_EXTICR1 to EXTICR4: the port of each external interrupt line (RM0433 section 12.3).
const SYSCFG_EXTICR: RegisterArray<u32> = RegisterArray::new::<Areas, SYSCFG, 0x08, 4, 4>();
/// The two-bit fields of GPIOx_MODER, GPIOx_OSPEEDR and GPIOx_PUPDR.
const MODE_INPUT: u32 = 0b00;
const MODE_OUTPUT: u32 = 0b01;
const MODE_ALTERNATE: u32 = 0b10;
const PULL_UP: u32 = 0b01;

/// Gives the register of the GPIO port of index `port` in `array`, or `None` for an index that is
/// not a port.
fn port_register(array: RegisterArray<u32>, port: u8) -> Option<Register<u32>> {
    array.get(usize::from(port))
}

fn wait_for(register: Register<u32>, mask: u32, value: u32) {
    // Each wait is for a clock or a regulator that the step before started; RM0433 gives each a
    // ready time of microseconds.
    // HA-ALLOW(HA-BOUNDED-LOOP): a ready flag of RM0433, set within microseconds.
    while register.read() & mask != value {}
}

/// Waits until the bits `mask` of `register` hold `value`, for at most [`USB_READY_POLLS`] reads.
/// Gives false when they do not.
fn wait_bounded(register: Register<u32>, mask: u32, value: u32) -> bool {
    for _ in 0..USB_READY_POLLS {
        if register.read() & mask == value {
            return true;
        }
    }
    false
}

/// Starts HSI48 and selects it for the USB peripherals, trims it with the clock recovery system
/// against the start-of-frame of USB2, stops the ULPI clock in sleep mode, and enables the supply
/// detector of the USB transceiver, which the board supplies directly (SPH-CHIP-H7-015). A clock or a supply that does not come ready does not stop the boot: the USB task
/// then finds a core that does not answer, and the device does not enumerate.
fn configure_usb() {
    RCC_CR.modify(0, CR_HSI48ON);
    let _ = wait_bounded(RCC_CR, CR_HSI48RDY, CR_HSI48RDY);
    RCC_D2CCIP2R.modify(D2CCIP2R_USBSEL, D2CCIP2R_USBSEL_HSI48);
    RCC_APB1HENR.modify(0, APB1H_CRS);
    let _ = RCC_APB1HENR.read();
    // CRS_CFGR is write-protected while CRS_CR.CEN is set, so the source comes first.
    CRS_CFGR.modify(CRS_CFGR_SYNCSRC, CRS_CFGR_SYNCSRC_USB2);
    CRS_CR.modify(0, CRS_CR_AUTOTRIMEN | CRS_CR_CEN);
    RCC_AHB1LPENR.write(usb_sleep_clocks(RCC_AHB1LPENR.read()));
    PWR_CR3.write(usb_supply(PWR_CR3.read()));
    let _ = wait_bounded(PWR_CR3, CR3_USB33RDY, CR3_USB33RDY);
}

/// Selects RMII for the Ethernet MAC before its clocks run, and enables the I/O compensation cell
/// with the CSI oscillator that it needs (SPH-CHIP-H7-027, SPH-CHIP-H7-029). A clock or a cell that
/// does not come ready does not stop the boot: the network task then finds a MAC whose software
/// reset does not end, and reports it.
fn configure_ethernet() {
    RCC_APB4ENR.modify(0, APB4_SYSCFG);
    let _ = RCC_APB4ENR.read();
    SYSCFG_PMCR.write(rmii_selection(SYSCFG_PMCR.read()));
    RCC_CR.modify(0, CR_CSION);
    let _ = wait_bounded(RCC_CR, CR_CSIRDY, CR_CSIRDY);
    SYSCFG_CCCSR.modify(0, CCCSR_EN);
    let _ = wait_bounded(SYSCFG_CCCSR, CCCSR_READY, CCCSR_READY);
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

/// Puts each controlled pin of the board in its inactive state: the level first, then the pull,
/// then the output mode, so that the pin never drives the other level (SPH-CHIP-H7-002).
fn pins_inactive(pins: &[ControlledPin]) {
    for controlled in pins {
        RCC_AHB4ENR.modify(0, port_clock(controlled.pin));
    }
    let _ = RCC_AHB4ENR.read();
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
/// other (SPH-PORT-027). Then gives each pin its alternate function and its output type, with the
/// pull-up enabled, so that the task that owns the peripheral owns no GPIO port
/// (SPH-CHIP-H7-010).
fn configure_task_peripherals(peripherals: &[TaskPeripheral]) {
    let enables = clock_enables(peripherals);
    RCC_AHB4ENR.modify(0, enables.ahb4);
    RCC_APB1LENR.modify(0, enables.apb1l);
    RCC_APB1HENR.modify(0, enables.apb1h);
    RCC_APB2ENR.modify(0, enables.apb2);
    RCC_AHB1ENR.modify(0, enables.ahb1);
    RCC_AHB3ENR.modify(0, enables.ahb3);
    RCC_APB4ENR.modify(0, enables.apb4);
    let _ = RCC_APB2ENR.read();
    let _ = RCC_APB4ENR.read();
    for peripheral in peripherals {
        configure_pins(peripheral);
    }
}

fn configure_pins(peripheral: &TaskPeripheral) {
    // A card detect switch is an input with its pull-up: the switch connects it to ground when a
    // card is in the slot (SPH-BLD-025).
    if let Some(input) = peripheral.input_pin {
        field(input, GPIO_PUPDR, PULL_UP);
        field(input, GPIO_MODER, MODE_INPUT);
    }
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
        field(pin, GPIO_OSPEEDR, peripheral.speed.field());
        field(pin, GPIO_PUPDR, PULL_UP);
        field(pin, GPIO_MODER, MODE_ALTERNATE);
    }
}

/// Sets the processor clock to 480 MHz from the HSE oscillator of the board (SPH-CHIP-H7-004,
/// SPH-CHIP-H7-019), and the kernel clocks of the serial buses (SPH-CHIP-H7-005). Earlier code can
/// leave the internal oscillator divided, another system clock, the PLLs on, and HSE on in either
/// mode, so the processor first returns to the undivided internal oscillator and stops each PLL. The
/// supply configuration is written before the voltage scale changes, because the voltage scale waits
/// for it after a power-on reset.
fn configure_clocks(oscillator: &Oscillator) {
    let values = setting(oscillator);
    RCC_CR.modify(CR_HSIDIV, 0);
    wait_for(RCC_CR, CR_HSIDIVF, CR_HSIDIVF);
    RCC_CFGR.modify(CFGR_SW, 0);
    wait_for(RCC_CFGR, CFGR_SWS, 0);
    RCC_CR.modify(CR_PLL1ON | CR_PLL23ON, 0);
    wait_for(RCC_CR, CR_PLL1RDY | CR_PLL23RDY, 0);
    PWR_CR3.write(CR3_LDO);
    wait_for(PWR_CSR1, CSR1_ACTVOSRDY, CSR1_ACTVOSRDY);
    PWR_D3CR.write(D3CR_VOS_SCALE1);
    wait_for(PWR_D3CR, D3CR_VOSRDY, D3CR_VOSRDY);
    RCC_APB4ENR.modify(0, APB4_SYSCFG);
    let _ = RCC_APB4ENR.read();
    SYSCFG_PWRCR.modify(0, PWRCR_ODEN);
    wait_for(PWR_D3CR, D3CR_VOSRDY, D3CR_VOSRDY);
    start_hse(oscillator.bypass);
    RCC_PLLCKSELR.write(values.pllckselr);
    RCC_PLLCFGR.write(values.pllcfgr);
    RCC_PLL1DIVR.write(values.pll1divr);
    RCC_CR.modify(0, CR_PLL1ON);
    wait_for(RCC_CR, CR_PLL1RDY, CR_PLL1RDY);
    FLASH_ACR.write(values.flash_acr);
    wait_for(FLASH_ACR, ACR_LATENCY_AND_DELAY, values.flash_acr);
    RCC_D1CFGR.write(values.d1cfgr);
    RCC_D2CFGR.write(values.d2cfgr);
    RCC_D3CFGR.write(values.d3cfgr);
    RCC_D2CCIP2R.modify(
        D2CCIP2R_USART | D2CCIP2R_I2C123,
        values.usart_clock | values.i2c_clock,
    );
    RCC_D3CCIPR.modify(D3CCIPR_I2C4, values.i2c4_clock);
    RCC_D1CCIPR.modify(D1CCIPR_PER, values.per_clock);
    RCC_D2CCIP1R.modify(
        D2CCIP1R_SPI123 | D2CCIP1R_FDCAN,
        values.spi_clock | values.fdcan_clock,
    );
    RCC_CFGR.modify(CFGR_SW, CFGR_SW_PLL1);
    wait_for(RCC_CFGR, CFGR_SWS, CFGR_SW_PLL1 << 3);
}

/// Stops HSE, sets its mode, and starts it again (SPH-CHIP-H7-018). HSEBYP can change only while HSE
/// is off, and the system clock and PLL1 no longer use HSE when this runs.
fn start_hse(bypass: bool) {
    RCC_CR.modify(CR_HSEON, 0);
    wait_for(RCC_CR, CR_HSERDY, 0);
    if bypass {
        RCC_CR.modify(0, CR_HSEBYP);
    } else {
        RCC_CR.modify(CR_HSEBYP, 0);
    }
    RCC_CR.modify(0, CR_HSEON);
    wait_for(RCC_CR, CR_HSERDY, CR_HSERDY);
}

/// Makes the pin of each external interrupt line of a task an input, connects the line to it with
/// its edge, and unmasks it for the processor; the interrupt controller of the processor stays masked until the owner unmasks it
/// (SPH-CHIP-H7-011).
fn configure_interrupt_lines(lines: &[InterruptLine]) {
    if lines.is_empty() {
        return;
    }
    RCC_APB4ENR.modify(0, APB4_SYSCFG);
    let _ = RCC_APB4ENR.read();
    for line in lines {
        // A pin leaves reset in analog mode, which disconnects the input that EXTI reads.
        let pin = Pin {
            port: line.port,
            number: u32::from(line.line),
        };
        RCC_AHB4ENR.modify(0, port_clock(pin));
        let _ = RCC_AHB4ENR.read();
        field(pin, GPIO_MODER, MODE_INPUT);
        let (index, shift) = port_selection(line.line);
        let mask = 0xF_u32.checked_shl(shift).unwrap_or(0);
        let port = wide(line.port).checked_shl(shift).unwrap_or(0);
        if let Some(exticr) = SYSCFG_EXTICR.get(index) {
            exticr.modify(mask, port);
        }
        let bit = line_bit(line.line);
        let rising = !matches_edge(line.edge, Edge::Falling);
        let falling = !matches_edge(line.edge, Edge::Rising);
        if rising {
            EXTI_RTSR1.modify(0, bit);
        }
        if falling {
            EXTI_FTSR1.modify(0, bit);
        }
        EXTI_CPUPR1.write(bit);
        EXTI_CPUIMR1.modify(0, bit);
    }
}

/// Tells whether an edge is exactly `only`.
fn matches_edge(edge: Edge, only: Edge) -> bool {
    edge == only
}

/// The first code after reset (SPH-CHIP-H7-002, SPH-CHIP-H7-009, SPH-CHIP-H7-003, SPH-CHIP-H7-004,
/// SPH-CHIP-H7-006). `controlled` holds the controlled pins of the board (SPH-BLD-031),
/// `oscillator` its HSE oscillator (SPH-BLD-041), and `bootloader` tells whether the board ends the
/// safe state of a debug build in the ROM bootloader (SPH-BLD-038). The peripherals of the tasks are
/// prepared later, when the shim core boots (SPH-PORT-063).
pub fn reset<P: Processor>(
    controlled: &[ControlledPin],
    oscillator: &Oscillator,
    bootloader: bool,
) {
    let mut steps = TargetReset::<P> {
        controlled,
        oscillator,
        processor: PhantomData,
    };
    reset_sequence(&mut steps, cfg!(debug_assertions), bootloader);
}

/// The register access of each step of the reset handler, in the order of [`reset_sequence`].
struct TargetReset<'board, P: Processor> {
    controlled: &'board [ControlledPin],
    oscillator: &'board Oscillator,
    processor: PhantomData<P>,
}

impl<P: Processor> ResetSteps for TargetReset<'_, P> {
    fn pins_inactive(&mut self) {
        pins_inactive(self.controlled);
    }

    fn use_kernel_vectors(&mut self) {
        P::use_kernel_vectors();
    }

    fn take_request(&mut self) -> u32 {
        let request = REQUEST.read();
        REQUEST.write(0);
        request
    }

    fn start_rom_bootloader(&mut self) {
        // The ROM bootloader gets the interrupt state of a reset, and enables the interrupts of its
        // USB code itself (SPH-ARCH-V7M-014).
        P::start_code(ROM_STACK.read(), ROM_ENTRY.read());
    }

    fn keep_debug_in_sleep(&mut self) {
        DBGMCU_CR.write(debug_in_sleep(DBGMCU_CR.read()));
    }

    /// Enables the debug clocks of D1 and D3 in DBGMCU_CR, then reads CPUID and DBGMCU_IDC
    /// (SPH-CHIP-H7-047, RM0433 section 60.5.8).
    fn identity_holds(&mut self) -> bool {
        DBGMCU_CR.write(with_debug_clocks(DBGMCU_CR.read()));
        is_stm32h74x(P::identity(), DBGMCU_IDC.read())
    }

    /// Halts with the controlled pins inactive. No peripheral has a clock yet, so no output is to
    /// stop, and the ROM bootloader is not started on a chip that the image does not serve. No task
    /// region holds a secret before the first task, so no region is cleared (SPH-PORT-100).
    fn enter_safe_state(&mut self) {
        enter_safe_state::<P>(self.controlled, &[], false, &[])
    }

    fn restore_sleep_clocks(&mut self) {
        for (index, value) in SLEEP_CLOCKS.into_iter().enumerate() {
            if let Some(register) = RCC_LPENR.get(index) {
                register.write(value);
            }
        }
    }

    fn configure_clocks(&mut self) {
        configure_clocks(self.oscillator);
    }

    /// Sets RCC_CR.HSECSSON after HSE is ready and PLL1 runs from it. The hardware starts the
    /// detector once HSE is ready, and a failure switches the processor to HSI and raises the
    /// non-maskable interrupt; the NMI repeats until RCC_CICR.HSECSSC clears RCC_CIFR.HSECSSF, and
    /// the safe state never clears it (RM0433, sections 8.5.3 and 8.6).
    fn enable_clock_security(&mut self) -> bool {
        RCC_CR.write(with_clock_security(RCC_CR.read()));
        clock_security_holds(RCC_CR.read())
    }
}

/// The start-up test of the chip layer, after [`reset`] and before the reset code copies the kernel
/// data (SPH-STK-054): March C- over each word of the DTCM and the AXI SRAM, with the stack of the
/// reset handler at `stack_top` (SPH-PORT-085). The caches are enabled after the test, so that the
/// test reaches the RAM and not the data cache (SPH-CHIP-H7-006). `K` continues the reset, or
/// commands the safe state on a failure.
pub fn start_up<P: Processor, K: AfterRamTest>(stack_top: u32) -> ! {
    start_up_ram_test::<P, H7Ram, CachesThen<P, K>>(stack_top)
}

/// Enables the caches through the processor operations, then continues as `K` (SPH-CHIP-H7-006).
struct CachesThen<P, K>(PhantomData<(P, K)>);

impl<P: Processor, K: AfterRamTest> AfterRamTest for CachesThen<P, K> {
    fn tested() -> ! {
        P::enable_caches();
        K::tested()
    }

    fn failed() -> ! {
        K::failed()
    }
}

/// The RAM of the start-up test: 32-bit words of the DTCM, and 64-bit words of the AXI SRAM, whose
/// ECC covers 64 bits.
struct H7Ram;

impl RamPlan for H7Ram {
    fn test(pass: RamPass, window: Ram) -> Result<(), RamFault> {
        let words = test_rams(&TESTED_WORDS, window, pass, &mut Word32);
        let Ok(()) = words else {
            return words;
        };
        test_rams(&TESTED_DOUBLES, window, pass, &mut Word64)
    }
}

/// The 32-bit access of a word of the DTCM.
struct Word32;

impl RamAccess for Word32 {
    const WIDTH: u32 = 4;
    const ONES: u64 = 0xFFFF_FFFF;

    fn write(&mut self, address: u32, ones: bool) {
        let value = if ones { u32::MAX } else { 0 };
        // SAFETY: the start-up test gives an aligned word of the DTCM, which the chip maps. No Rust
        // value lives in the word: the kernel data is not yet copied, and the stack of the test is
        // outside the part that the pass tests.
        unsafe { ram_word::<u32>(address).write_volatile(value) }
    }

    fn read(&mut self, address: u32) -> u64 {
        // SAFETY: as for `write`.
        u64::from(unsafe { ram_word::<u32>(address).read_volatile() })
    }
}

/// The 64-bit access of a word of the AXI SRAM: one store writes the word and its ECC code.
struct Word64;

impl RamAccess for Word64 {
    const WIDTH: u32 = 8;
    const ONES: u64 = u64::MAX;

    fn write(&mut self, address: u32, ones: bool) {
        let value = if ones { u64::MAX } else { 0 };
        // SAFETY: the start-up test gives an 8-byte aligned word of the AXI SRAM, which the chip
        // maps and which holds no Rust value before the first task.
        unsafe { ram_word::<u64>(address).write_volatile(value) }
    }

    fn read(&mut self, address: u32) -> u64 {
        // SAFETY: as for `write`.
        unsafe { ram_word::<u64>(address).read_volatile() }
    }
}

/// The word of the tested RAM at `address`.
fn ram_word<T>(address: u32) -> *mut T {
    core::ptr::with_exposed_provenance_mut(usize::try_from(address).unwrap_or(0))
}

/// Stops each peripheral that the board names for the safe state, when its clock runs. A peripheral
/// with no clock generates no signal (SPH-CHIP-H7-008).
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

/// The steps of the safe state of the STM32H7x3: the controlled pins inactive and the named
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

/// The safe state (SPH-CHIP-H7-008, SPH-CHIP-H7-009): the controlled pins of the board inactive, the
/// peripherals that the board names stopped, and then each byte of each region of `secrets` zero
/// (SPH-PORT-100). `bootloader` tells whether the board ends the safe state of a debug build in the
/// ROM bootloader (SPH-PORT-071). The caller disables interrupts first.
///
/// Known limitation: task memory is write-back cached (SPH-CHIP-H7-023), and the safe state cleans
/// no data cache. The zeros of a secret region can therefore stay in the data cache while the RAM
/// keeps the earlier bytes until a reset. A physical read of the RAM can then find the secret.
pub fn enter_safe_state<P: Processor>(
    controlled: &[ControlledPin],
    stops: &[Stop],
    bootloader: bool,
    secrets: &[RegionEntry],
) -> ! {
    apply_safe_state(&mut ChipSafeState { controlled, stops }, secrets);
    if safe_state(cfg!(debug_assertions), bootloader) == SafeState::ReturnToBootloader {
        REQUEST.write(DFU_REQUEST);
        P::reset_system();
    }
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

/// The first address of the flash, as a `usize`.
const FLASH_ORIGIN: usize = 0x0800_0000;

/// Computes the CRC-32C of the `length` bytes of flash from `start` with the general CRC unit, or
/// gives `None` for a range that is empty or not in the flash (SPH-CHIP-H7-045). The unit is set
/// for each range: the polynomial, CRC_CR, then CRC_INIT, which loads CRC_DR. The bytes up to the
/// first word boundary and after the last one are byte writes, the rest word writes; the read of
/// CRC_DR after the last write gives the result (RM0433, section 21.3.3).
fn crc_unit_crc32c(start: u32, length: u32) -> Option<u32> {
    if !in_flash(start, length) {
        return None;
    }
    RCC_AHB4ENR.modify(0, AHB4_CRC);
    let _ = RCC_AHB4ENR.read();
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

/// The word registers of each RAMECC unit, in the order of [`RAMECC_UNITS`], from offset 0 to offset
/// 0xA4: RAMECC_IER, and RAMECC_MxCR and RAMECC_MxSR of each monitor (RM0433, section 3.4.8).
const RAMECC_REGISTERS: [RegisterArray<u32>; 3] = [
    RegisterArray::new::<Areas, 0x5200_9000, 0, 4, 42>(),
    RegisterArray::new::<Areas, 0x4802_3000, 0, 4, 42>(),
    RegisterArray::new::<Areas, 0x5802_7000, 0, 4, 42>(),
];

/// Gives the register at `offset` of the RAMECC unit of index `unit`, or `None` for a unit or an
/// offset that does not exist.
fn ramecc_register(unit: usize, offset: Option<usize>) -> Option<Register<u32>> {
    let (Some(registers), Some(offset)) = (RAMECC_REGISTERS.get(unit), offset) else {
        return None;
    };
    let Some(index) = offset.checked_div(4) else {
        return None;
    };
    registers.get(index)
}

/// Enables the reports of the memory errors after the start-up RAM test (SPH-CHIP-H7-043,
/// SPH-CHIP-H7-044): the flags that the test or an earlier run left are cleared first, then the
/// double-error interrupt of each RAMECC monitor and its unit, then SNECCERRIE and DBECCERRIE of each
/// flash bank, which needs the unlock of FLASH_CRx (RM0433, sections 3.4 and 4.5.1). FLASH_CRx is
/// locked again after the write. The shim core enables the interrupts in the processor
/// (SPH-SHIM-063).
fn enable_memory_error_reports() {
    for (unit, (_, monitors)) in RAMECC_UNITS.iter().enumerate() {
        for monitor in 1..=*monitors {
            if let Some(sr) = ramecc_register(unit, monitor_sr_offset(monitor)) {
                sr.write(ramecc_clear(RAMECC_SEDCF | RAMECC_DOUBLE));
            }
            if let Some(cr) = ramecc_register(unit, monitor_cr_offset(monitor)) {
                cr.write(RAMECC_MCR_VALUE);
            }
        }
        if let Some(ier) = ramecc_register(unit, Some(0)) {
            ier.write(RAMECC_IER_VALUE);
        }
    }
    for bank in 0..2 {
        let (Some(keyr), Some(cr), Some(ccr)) = (
            FLASH_KEYRS.get(bank),
            FLASH_CRS.get(bank),
            FLASH_CCRS.get(bank),
        ) else {
            continue;
        };
        ccr.write(FLASH_SNECCERR | FLASH_DBECCERR);
        if cr.read() & FLASH_LOCK != 0 {
            for key in FLASH_KEYS {
                keyr.write(key);
            }
        }
        cr.write(with_flash_ecc_interrupts(cr.read()));
        cr.modify(0, FLASH_LOCK);
    }
}

/// Reads back the configuration of the memory error reports after their enable (SPH-PORT-114):
/// RAMECC_MxCR of each monitor, RAMECC_IER of each unit, and the ECC interrupt enables of FLASH_CRx of
/// each bank. Gives false when one of them does not hold the value that the chip layer wrote.
fn memory_error_reports_hold() -> bool {
    for (unit, (_, monitors)) in RAMECC_UNITS.iter().enumerate() {
        for monitor in 1..=*monitors {
            let Some(cr) = ramecc_register(unit, monitor_cr_offset(monitor)) else {
                return false;
            };
            if !ramecc_monitor_holds(cr.read()) {
                return false;
            }
        }
        let Some(ier) = ramecc_register(unit, Some(0)) else {
            return false;
        };
        if !ramecc_unit_holds(ier.read()) {
            return false;
        }
    }
    for bank in 0..2 {
        let Some(cr) = FLASH_CRS.get(bank) else {
            return false;
        };
        if !flash_ecc_holds(cr.read()) {
            return false;
        }
    }
    true
}

/// Reads and clears the status of each RAMECC monitor, and gives what it found.
fn take_ramecc_report() -> ErrorReport {
    let mut report = ErrorReport::default();
    for (unit, (_, monitors)) in RAMECC_UNITS.iter().enumerate() {
        for monitor in 1..=*monitors {
            let Some(sr) = ramecc_register(unit, monitor_sr_offset(monitor)) else {
                continue;
            };
            let status = sr.read();
            sr.write(ramecc_clear(status & (RAMECC_SEDCF | RAMECC_DOUBLE)));
            report = report.with(ramecc_report(status));
        }
    }
    report
}

/// Reads and clears the ECC flags of each flash bank, and gives what it found. The clear needs no
/// unlock (RM0433, section 4.8).
fn take_flash_report() -> ErrorReport {
    let mut report = ErrorReport::default();
    for bank in 0..2 {
        let (Some(sr), Some(ccr)) = (FLASH_SRS.get(bank), FLASH_CCRS.get(bank)) else {
            continue;
        };
        let status = sr.read();
        ccr.write(status & (FLASH_SNECCERR | FLASH_DBECCERR));
        report = report.with(flash_report(status));
    }
    report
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
/// of the peripherals (SPH-CHIP-H7-014).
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
/// the other pins (SPH-CHIP-H7-014). The output level goes through GPIOx_BSRR.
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

/// Pulses the reset bits of a peripheral, then sets its clock and its pins again (SPH-CHIP-H7-013).
fn reset_peripheral(peripheral: &TaskPeripheral) {
    let bits = reset_bits(peripheral);
    RCC_AHB4RSTR.modify(0, bits.ahb4);
    RCC_APB1LRSTR.modify(0, bits.apb1l);
    RCC_APB1HRSTR.modify(0, bits.apb1h);
    RCC_APB2RSTR.modify(0, bits.apb2);
    RCC_AHB1RSTR.modify(0, bits.ahb1);
    RCC_AHB3RSTR.modify(0, bits.ahb3);
    RCC_APB4RSTR.modify(0, bits.apb4);
    let _ = RCC_APB2RSTR.read();
    let _ = RCC_APB4RSTR.read();
    RCC_AHB4RSTR.modify(bits.ahb4, 0);
    RCC_APB1LRSTR.modify(bits.apb1l, 0);
    RCC_APB1HRSTR.modify(bits.apb1h, 0);
    RCC_APB2RSTR.modify(bits.apb2, 0);
    RCC_AHB1RSTR.modify(bits.ahb1, 0);
    RCC_AHB3RSTR.modify(bits.ahb3, 0);
    RCC_APB4RSTR.modify(bits.apb4, 0);
    configure_task_peripherals(core::slice::from_ref(peripheral));
}

/// The chip layer of the STM32H7x3, with the processor operations `P` of the architecture layer
/// (SPH-PORT-065).
pub struct Stm32h7x3<P: Processor> {
    clock: Clock,
    lines: &'static [InterruptLine],
    restarts: Restarts,
    ports: [PortState; PORT_COUNT],
    safe: SafeOutputs,
    /// The corrected errors of the RAM and of the flash since the last step of each (SPH-PORT-087).
    corrected: Corrected,
    processor: PhantomData<P>,
}

/// The counts of the corrected memory errors since the last self-test step of each.
#[derive(Clone, Copy, Debug, Default)]
struct Corrected {
    ram: u32,
    flash: u32,
}

/// The controlled pins of the board, the peripherals that its safe state stops (SPH-BLD-031), and the
/// end of the safe state of a debug build (SPH-BLD-038).
#[derive(Clone, Copy, Debug)]
pub struct SafeOutputs {
    /// The controlled pins, with their inactive states.
    pub controlled: &'static [ControlledPin],
    /// The peripherals that the safe state stops.
    pub stops: &'static [Stop],
    /// True when the safe state of a debug build ends in the ROM bootloader.
    pub bootloader: bool,
}

impl<P: Processor> Stm32h7x3<P> {
    /// Starts TIM2 at 1 MHz with no interrupt source. The shim core asks the architecture layer to
    /// enable the alarm interrupt at the priority of each trap (SPH-SHIM-046), and the image table
    /// holds no record of it, so the shim core never masks it. Then enables the memory error reports
    /// and reads their configuration back; a value that does not hold commands the safe state before
    /// the first task runs (SPH-PORT-114).
    pub fn start(
        lines: &'static [InterruptLine],
        restarts: Restarts,
        safe: SafeOutputs,
    ) -> Stm32h7x3<P> {
        RCC_APB1LENR.modify(0, APB1L_TIM2);
        let _ = RCC_APB1LENR.read();
        TIM_CR1.write(0);
        TIM_DIER.write(0);
        TIM_PSC.write(TIMER_PRESCALER);
        TIM_ARR.write(u32::MAX);
        TIM_EGR.write(EGR_UG);
        TIM_SR.write(0);
        TIM_CR1.write(CR1_CEN);
        enable_memory_error_reports();
        if !memory_error_reports_hold() {
            enter_safe_state::<P>(safe.controlled, safe.stops, safe.bootloader, &[]);
        }
        Stm32h7x3 {
            clock: Clock::start(TIM_CNT.read()),
            lines,
            restarts,
            ports: [PortState::default(); PORT_COUNT],
            safe,
            corrected: Corrected::default(),
            processor: PhantomData,
        }
    }

    /// Reads the status registers of the source of `source`, adds the corrected errors to their
    /// count, and tells whether an error was uncorrectable.
    fn take_report(&mut self, source: FaultSource) -> bool {
        if let FaultSource::Ramecc = source {
            let report = take_ramecc_report();
            self.corrected.ram = self.corrected.ram.saturating_add(report.corrected);
            return report.uncorrectable;
        }
        if let FaultSource::Flash = source {
            let report = take_flash_report();
            self.corrected.flash = self.corrected.flash.saturating_add(report.corrected);
            return report.uncorrectable;
        }
        true
    }
}

impl<P: Processor> Chip for Stm32h7x3<P> {
    const SELF_TEST_STEPS: &'static [SelfTestStep] = &SELF_TEST_STEPS;
    const SAFETY_MECHANISMS: &'static [Mechanism] = &SAFETY_MECHANISMS;
    const TASK_PERIPHERAL_AREAS: &'static [Area] = &crate::peripherals::TASK_PERIPHERAL_AREAS;
    const SAFETY_TASK_AREAS: &'static [Area] = &crate::peripherals::SAFETY_TASK_AREAS;
    const READ_ONLY_AREAS: &'static [Area] = &crate::peripherals::READ_ONLY_AREAS;
    const FAULT_IRQS: &'static [u8] = &FAULT_IRQS;

    /// Reads and clears the flags of the flash banks or of the RAMECC monitors: a double error is
    /// uncorrectable, a single error is counted (SPH-CHIP-H7-043, SPH-CHIP-H7-044). An interrupt that
    /// finds no flag set changes no count. A flash double error also gives a bus error to the reader,
    /// which the architecture layer reports as a fault (RM0433, section 4.7.7).
    fn fault_report(&mut self, irq: u8) -> bool {
        self.take_report(fault_source(irq))
    }

    /// Runs a step of the corrected errors: it reads and clears the flags that no interrupt
    /// reported, takes the count since the last step, resets it, and passes when it is zero
    /// (SPH-PORT-087). An uncorrectable error that the step finds fails it; its interrupt gives the
    /// safe state.
    fn run_chip_step(&mut self, step: u8) -> bool {
        let source = if step == RAM_ERRORS_STEP {
            FaultSource::Ramecc
        } else if step == FLASH_ERRORS_STEP {
            FaultSource::Flash
        } else {
            return false;
        };
        let uncorrectable = self.take_report(source);
        let count = if step == RAM_ERRORS_STEP {
            core::mem::take(&mut self.corrected.ram)
        } else {
            core::mem::take(&mut self.corrected.flash)
        };
        !uncorrectable && no_corrected_error(count)
    }

    fn alarm_irq(&self) -> u8 {
        ALARM_IRQ
    }

    /// Prepares the USB clocks when a task owns a USB peripheral, and the clocks and pins of each
    /// peripheral and each external interrupt line of the tasks (SPH-PORT-063, SPH-CHIP-H7-010,
    /// SPH-CHIP-H7-011, SPH-CHIP-H7-015). The chip has no bus-level access control
    /// (SPH-CHIP-H7-012), so the region records add nothing to the manifest lists.
    fn prepare_peripherals(&mut self, _regions: &[RegionEntry]) {
        if needs_usb(self.restarts.peripherals) {
            configure_usb();
        }
        // The interface select comes before the clocks of the MAC (SPH-CHIP-H7-027).
        if needs_ethernet(self.restarts.peripherals) {
            configure_ethernet();
        }
        configure_task_peripherals(self.restarts.peripherals);
        configure_interrupt_lines(self.lines);
        // The pin restore puts back the state that this step gave each pin (SPH-CHIP-H7-014), so
        // the record comes after the pins are set.
        self.ports = record_ports(self.restarts.peripherals);
    }

    /// The STM32H7x3 runs the system on its one Cortex-M7 core.
    fn core(&self) -> u8 {
        0
    }

    fn now_us(&mut self) -> u64 {
        self.clock.update(TIM_CNT.read())
    }

    /// Reads the 96-bit unique device ID (SPH-CHIP-H7-031).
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
        enter_safe_state::<P>(
            self.safe.controlled,
            self.safe.stops,
            self.safe.bootloader,
            secrets,
        )
    }

    /// Computes the CRC-32C of a range of the flash with the general CRC unit (SPH-PORT-101,
    /// SPH-CHIP-H7-045).
    fn crc32c_of(&mut self, start: u32, length: u32) -> Option<u32> {
        crc_unit_crc32c(start, length)
    }

    /// Clears the pending state of each external interrupt line on `irq` (SPH-SHIM-027). Lines 5
    /// to 9 and 10 to 15 share one interrupt each, and all lines of one interrupt belong to one task
    /// (SPH-BLD-021), so each of them is cleared.
    fn acknowledge(&mut self, irq: u8) {
        if !is_line_irq(self.lines, irq) {
            return;
        }
        let mut bits = 0;
        for line in self.lines {
            if line.irq == irq {
                bits |= line_bit(line.line);
            }
        }
        EXTI_CPUPR1.write(bits);
    }

    /// Resets each peripheral that a restart of `task` resets, and sets its clock and its pins
    /// again. For a GPIO port it puts back only the pins that the task holds (SPH-SUP-011,
    /// SPH-CHIP-H7-014).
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
