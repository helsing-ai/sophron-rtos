// @relation(SPH-CHIP-L4-015, SPH-CHIP-L4-036, SPH-CHIP-L4-035, SPH-CHIP-L4-032, SPH-CHIP-L4-013, SPH-CHIP-L4-024, SPH-CHIP-L4-028, SPH-CHIP-L4-009, SPH-CHIP-L4-002, SPH-CHIP-L4-003, SPH-CHIP-L4-006, SPH-CHIP-L4-014, SPH-CHIP-L4-007, SPH-CHIP-L4-005, SPH-CHIP-L4-018, SPH-CHIP-L4-016, SPH-CHIP-L4-017, SPH-CHIP-L4-019, SPH-CHIP-L4-021, SPH-CHIP-L4-022, SPH-CHIP-L4-030, SPH-CHIP-L4-031, SPH-CHIP-L4-008, SPH-CHIP-L4-020, SPH-CHIP-L4-025, SPH-CHIP-L4-001, SPH-PORT-027, SPH-PORT-059, SPH-PORT-061, SPH-PORT-063, SPH-PORT-085, SPH-PORT-095, SPH-PORT-096, SPH-PORT-100, SPH-PORT-105, SPH-PORT-106, SPH-PORT-107, SPH-PORT-108, SPH-SHIM-013, SPH-SHIM-014, SPH-SUP-011, SPH-STK-054, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The register access of the chip layer for the STM32L431. Each register is a constant that the
//! compiler checks (SPH-PORT-096); each value and decision is in a host-tested module.

use crate::backup::open_backup_domain;
use crate::board::SELF_TEST_STEPS;
use crate::bus::Bus;
use crate::clock::{ALARM_IRQ, Clock, alarm_compare, passed};
use crate::clocks::{
    CR_HSION, CR_HSIRDY, ClockFault, PllSource, READY_POLLS, TIMER_PRESCALER, configure_clocks,
};
use crate::controlled::{ControlledPin, Stop, inactive_word};
use crate::identity::{
    DBGMCU_IDCODE, UID_BASE, Variant, clock_checks, device_id_of, has_device_id, identity_holds,
};
use crate::mechanisms::SAFETY_MECHANISMS;
use crate::nmi::{eccr_clear, report_address};
use crate::peripherals::{
    RestartAction, TaskPeripheral, clock_enables, kernel_clocks, port_clock, reset_bits,
    restart_action,
};
use crate::pins::{OutputType, PORT_COUNT, Pin};
use crate::ram::TESTED_RAM;
use crate::registers::{Areas, FLASH, RCC, RCC_APB1ENR1, RCC_CR, reg};
use crate::reset::{ResetSteps, StartFault, reset_sequence};
use crate::reset_flags::clear_reset_flags;
use crate::restore::{PortState, level_word, restored};
use crate::sleep_clocks::restore_sleep_clocks;
use core::marker::PhantomData;
use hs_sophron_register::{Register, RegisterArray};
use hs_sophron_shim_core::{
    AfterRamTest, Area, Chip, Mechanism, Processor, Ram, RamAccess, RamFault, RamPass, RamPlan,
    SafeStateSteps, SelfTestStep, apply_safe_state, start_up_ram_test, test_rams,
};
use hs_sophron_table::RegionEntry;
use hs_sophron_task::{DeviceId, TaskIndex};

/// DBGMCU_IDCODE (RM0394, section 47.6.1).
const IDCODE: Register<u32> = reg::<DBGMCU_IDCODE, 0>();
/// The three words of the unique device ID (RM0394, section 48.1).
const UID_WORDS: [Register<u32>; 3] = [
    reg::<UID_BASE, 0x00>(),
    reg::<UID_BASE, 0x04>(),
    reg::<UID_BASE, 0x08>(),
];

/// RCC_AHB1RSTR, RCC_AHB2RSTR, RCC_APB1RSTR1 and RCC_APB2RSTR (RM0394, sections 6.4.9 to 6.4.14).
const RCC_AHB1RSTR: Register<u32> = reg::<RCC, 0x28>();
const RCC_AHB2RSTR: Register<u32> = reg::<RCC, 0x2C>();
const RCC_APB1RSTR1: Register<u32> = reg::<RCC, 0x38>();
const RCC_APB2RSTR: Register<u32> = reg::<RCC, 0x40>();
/// RCC_AHB1ENR, RCC_AHB2ENR and RCC_APB2ENR (RM0394, sections 6.4.15 to 6.4.20).
const RCC_AHB1ENR: Register<u32> = reg::<RCC, 0x48>();
const RCC_AHB2ENR: Register<u32> = reg::<RCC, 0x4C>();
const RCC_APB2ENR: Register<u32> = reg::<RCC, 0x60>();
/// RCC_CIFR (RM0394, section 6.4.7).
const RCC_CIFR: Register<u32> = reg::<RCC, 0x1C>();
/// FLASH_ECCR (RM0394, section 3.7.7).
const FLASH_ECCR: Register<u32> = reg::<FLASH, 0x18>();
/// SYSCFG_CFGR2 (RM0394, table 2 and section 9.2.8).
const SYSCFG_CFGR2: Register<u32> = reg::<0x4001_0000, 0x1C>();
/// RCC_CCIPR (RM0394, section 6.4.27).
const RCC_CCIPR: Register<u32> = reg::<RCC, 0x88>();
/// RCC_APB1ENR1.TIM2EN and RCC_APB1RSTR1.TIM2RST, bit 0 (RM0394, sections 6.4.12 and 6.4.18).
const APB1_TIM2: u32 = 1;

/// TIM2 (RM0394, table 2 and section 27.4).
const TIM2: usize = 0x4000_0000;
const TIM_CR1: Register<u32> = reg::<TIM2, 0x00>();
const TIM_DIER: Register<u32> = reg::<TIM2, 0x0C>();
const TIM_SR: Register<u32> = reg::<TIM2, 0x10>();
const TIM_EGR: Register<u32> = reg::<TIM2, 0x14>();
const TIM_CCMR1: Register<u32> = reg::<TIM2, 0x18>();
const TIM_CNT: Register<u32> = reg::<TIM2, 0x24>();
const TIM_PSC: Register<u32> = reg::<TIM2, 0x28>();
const TIM_ARR: Register<u32> = reg::<TIM2, 0x2C>();
const TIM_CCR1: Register<u32> = reg::<TIM2, 0x34>();
/// TIMx_CR1.CEN, bit 0.
const CR1_CEN: u32 = 1;
/// TIMx_EGR.UG, bit 0: loads the prescaler (RM0394, section 27.4.6).
const EGR_UG: u32 = 1;
/// TIMx_DIER.CC1IE, TIMx_SR.CC1IF and TIMx_EGR.CC1G, bit 1.
const CC1: u32 = 1 << 1;

/// The base of GPIOA; each port has 0x400 bytes, in the order A to H (RM0394, table 2).
const GPIOA: usize = 0x4800_0000;
/// The stride of the GPIO ports.
const PORT_STRIDE: usize = 0x400;

/// One register of each GPIO port, at `OFFSET` in the port (RM0394, section 8.5).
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
/// The two-bit fields of GPIOx_MODER and GPIOx_OSPEEDR (RM0394, sections 8.5.1 and 8.5.3).
const MODE_OUTPUT: u32 = 0b01;
const MODE_ALTERNATE: u32 = 0b10;
const MODE_ANALOG: u32 = 0b11;
const SPEED_MEDIUM: u32 = 0b01;

/// The volatile access of the registers of the chip, for the start sequence.
struct Volatile;

impl Bus for Volatile {
    fn read(&mut self, register: Register<u32>) -> u32 {
        register.read()
    }

    fn write(&mut self, register: Register<u32>, value: u32) {
        register.write(value);
    }
}

/// Gives the register of the GPIO port of index `port` in `array`, or `None` for an index that is
/// not a port.
fn port_register(array: RegisterArray<u32>, port: u8) -> Option<Register<u32>> {
    array.get(usize::from(port))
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

/// Drives each controlled pin of the board to its inactive level: the clock of its port, the level
/// in BSRR, then the push-pull stage, then the pull, then output mode, so that the pin never drives
/// the other level (SPH-CHIP-L4-005).
fn pins_inactive(pins: &[ControlledPin]) {
    for controlled in pins {
        RCC_AHB2ENR.modify(0, port_clock(controlled.pin));
    }
    let _ = RCC_AHB2ENR.read();
    for controlled in pins {
        let pin = controlled.pin;
        if let Some(bsrr) = port_register(GPIO_BSRR, pin.port) {
            bsrr.write(inactive_word(*controlled));
        }
        if let Some(otyper) = port_register(GPIO_OTYPER, pin.port) {
            otyper.modify(1_u32.checked_shl(pin.number).unwrap_or(0), 0);
        }
        field(pin, GPIO_PUPDR, controlled.pull);
        field(pin, GPIO_MODER, MODE_OUTPUT);
    }
}

/// Resets each peripheral of the tasks through RCC, then enables its clock and the clock of the GPIO
/// port of each of its pins, and of no other (SPH-CHIP-L4-006, SPH-CHIP-L4-022). Then gives each pin its
/// alternate function and its output type.
fn configure_task_peripherals(peripherals: &[TaskPeripheral]) {
    let resets = reset_bits(peripherals);
    pulse_resets(resets.ahb1, resets.ahb2, resets.apb1, resets.apb2);
    let enables = clock_enables(peripherals);
    RCC_AHB1ENR.modify(0, enables.ahb1);
    RCC_AHB2ENR.modify(0, enables.ahb2);
    RCC_APB1ENR1.modify(0, enables.apb1);
    RCC_APB2ENR.modify(0, enables.apb2);
    let _ = RCC_APB2ENR.read();
    for peripheral in peripherals {
        configure_pins(peripheral);
    }
}

/// Sets and then clears the given bits of the reset registers.
fn pulse_resets(ahb1: u32, ahb2: u32, apb1: u32, apb2: u32) {
    RCC_AHB1RSTR.modify(0, ahb1);
    RCC_AHB2RSTR.modify(0, ahb2);
    RCC_APB1RSTR1.modify(0, apb1);
    RCC_APB2RSTR.modify(0, apb2);
    let _ = RCC_APB2RSTR.read();
    RCC_AHB1RSTR.modify(ahb1, 0);
    RCC_AHB2RSTR.modify(ahb2, 0);
    RCC_APB1RSTR1.modify(apb1, 0);
    RCC_APB2RSTR.modify(apb2, 0);
}

/// Gives each pin of a peripheral its alternate function, its output type and its speed, then
/// alternate function mode; each pin of the ADC takes analog mode (SPH-CHIP-L4-025).
fn configure_pins(peripheral: &TaskPeripheral) {
    if peripheral.analog {
        for analog in peripheral.pins {
            field(analog.pin, GPIO_MODER, MODE_ANALOG);
        }
        return;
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
        field(pin, GPIO_OSPEEDR, SPEED_MEDIUM);
        field(pin, GPIO_MODER, MODE_ALTERNATE);
    }
}

/// Starts the HSI16 when a peripheral of a task needs it as its kernel clock, and sets the kernel
/// clock selection of each peripheral of the tasks (SPH-CHIP-L4-024). Gives false when HSIRDY does not set
/// within its bound.
fn configure_kernel_clocks(peripherals: &[TaskPeripheral]) -> bool {
    let kernel = kernel_clocks(peripherals);
    if kernel.hsi16 {
        RCC_CR.modify(0, CR_HSION);
        if !crate::bus::wait_for(&mut Volatile, RCC_CR, CR_HSIRDY, CR_HSIRDY, READY_POLLS) {
            return false;
        }
    }
    RCC_CCIPR.modify(kernel.clear, kernel.set);
    true
}

/// The first code after the memory preparation (SPH-CHIP-L4-005, SPH-CHIP-L4-007, SPH-CHIP-L4-009). `controlled`
/// holds the controlled pins of the board (SPH-BLD-031), `variant` the chip of the kernel image
/// (SPH-CHIP-L4-008), and `source` the PLL source that the oscillator of the board selects
/// (SPH-CHIP-L4-010, SPH-CHIP-L4-036). The peripherals of the tasks are prepared later, when the shim
/// core boots.
pub fn reset<P: Processor>(variant: Variant, source: PllSource, controlled: &[ControlledPin]) {
    let mut steps = TargetReset::<P> {
        variant,
        source,
        controlled,
        processor: PhantomData,
    };
    reset_sequence(&mut steps);
}

/// The register access of each step of the reset handler, in the order of [`reset_sequence`].
struct TargetReset<'board, P: Processor> {
    variant: Variant,
    source: PllSource,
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

    /// Reads CPUID and DBGMCU_IDCODE (SPH-CHIP-L4-007, RM0394 section 47.6.1).
    fn identity_holds(&mut self) -> bool {
        identity_holds(self.variant, P::identity(), IDCODE.read())
    }

    fn configure_clocks(&mut self) -> Result<(), ClockFault> {
        restore_sleep_clocks(&mut Volatile);
        configure_clocks(&mut Volatile, clock_checks(self.variant), self.source)
    }

    /// Halts with the controlled pins inactive. No peripheral of a task has a clock yet, so no output
    /// is to stop, and no task region holds a secret before the first task (SPH-PORT-100).
    fn enter_safe_state(&mut self, _cause: StartFault) {
        enter_safe_state(self.controlled, &[], &[])
    }
}

/// The start-up test of the chip layer, after [`reset`] and before the reset code copies the kernel
/// data (SPH-STK-054): March C- over each word from 0x2000_0100 to 0x2000_FFFF, with the stack of the
/// reset handler at `stack_top` (SPH-CHIP-L4-018). The bootloader record region is not tested
/// (SPH-CHIP-L4-003). `K` continues the reset, or commands the safe state on a failure.
pub fn start_up<P: Processor, K: AfterRamTest>(stack_top: u32) -> ! {
    start_up_ram_test::<P, L4Ram, K>(stack_top)
}

/// The RAM of the start-up test: 32-bit words of the SRAM above the bootloader record region.
struct L4Ram;

impl RamPlan for L4Ram {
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
        // SAFETY: the start-up test gives an aligned word of the SRAM above the bootloader record region,
        // which the chip maps. No Rust value lives in the word: the kernel data is not yet copied, and the stack
        // of the test is outside the part that the pass tests.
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
/// with no clock generates no signal (SPH-CHIP-L4-030).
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

/// The steps of the safe state: the controlled pins inactive and the named peripherals stopped, then
/// the secret regions zero (SPH-PORT-100).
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

/// The safe state (SPH-CHIP-L4-030): the controlled pins of the board inactive, the peripherals that
/// the board names stopped, each byte of each region of `secrets` zero (SPH-PORT-100), then a halt.
/// An independent watchdog that earlier code started resets the chip after the halt. The caller
/// disables interrupts first.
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

/// The controlled pins of the board and the peripherals that its safe state stops (SPH-BLD-031).
#[derive(Clone, Copy, Debug)]
pub struct SafeOutputs {
    /// The controlled pins, with their inactive states.
    pub controlled: &'static [ControlledPin],
    /// The peripherals that the safe state stops.
    pub stops: &'static [Stop],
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

/// Gives the registers of the GPIO port of index `index`, or `None` for an index that is not a port.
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

/// Records the pin configuration of each GPIO port of a task, after the preparation set the pins of
/// the peripherals.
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
/// the other pins. The output level goes through GPIOx_BSRR.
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

/// Pulses the reset bits of a peripheral, then sets its clock and its pins again.
fn reset_peripheral(peripheral: &TaskPeripheral) {
    let bits = peripheral.reset;
    pulse_resets(bits.ahb1, bits.ahb2, bits.apb1, bits.apb2);
    configure_task_peripherals(core::slice::from_ref(peripheral));
}

/// The chip layer of the STM32L431, with the processor operations `P` of the architecture layer
/// (SPH-PORT-065).
pub struct Stm32l4<P: Processor> {
    variant: Variant,
    clock: Clock,
    restarts: Restarts,
    ports: [PortState; PORT_COUNT],
    safe: SafeOutputs,
    processor: PhantomData<P>,
}

impl<P: Processor> Stm32l4<P> {
    /// Clears the reset flags (SPH-CHIP-L4-014), then resets TIM2 through RCC and starts it at
    /// 1 MHz with no interrupt source (SPH-CHIP-L4-006, SPH-CHIP-L4-016). The shim core asks the architecture
    /// layer to enable the alarm interrupt at the priority of each trap (SPH-SHIM-046).
    pub fn start(variant: Variant, restarts: Restarts, safe: SafeOutputs) -> Stm32l4<P> {
        clear_reset_flags(&mut Volatile);
        open_backup_domain(&mut Volatile);
        RCC_APB1RSTR1.modify(0, APB1_TIM2);
        let _ = RCC_APB1RSTR1.read();
        RCC_APB1RSTR1.modify(APB1_TIM2, 0);
        RCC_APB1ENR1.modify(0, APB1_TIM2);
        let _ = RCC_APB1ENR1.read();
        TIM_CR1.write(0);
        TIM_DIER.write(0);
        TIM_CCMR1.write(0);
        TIM_PSC.write(TIMER_PRESCALER);
        TIM_ARR.write(u32::MAX);
        TIM_EGR.write(EGR_UG);
        TIM_SR.write(0);
        TIM_CR1.write(CR1_CEN);
        Stm32l4 {
            variant,
            clock: Clock::start(TIM_CNT.read()),
            restarts,
            ports: [PortState::default(); PORT_COUNT],
            safe,
            processor: PhantomData,
        }
    }
}

impl<P: Processor> Chip for Stm32l4<P> {
    const SELF_TEST_STEPS: &'static [SelfTestStep] = &SELF_TEST_STEPS;
    const SAFETY_MECHANISMS: &'static [Mechanism] = &SAFETY_MECHANISMS;
    const TASK_PERIPHERAL_AREAS: &'static [Area] = &crate::peripherals::TASK_PERIPHERAL_AREAS;
    const SAFETY_TASK_AREAS: &'static [Area] = &crate::peripherals::SAFETY_TASK_AREAS;
    const READ_ONLY_AREAS: &'static [Area] = &crate::peripherals::READ_ONLY_AREAS;

    /// Reads FLASH_ECCR, clears ECCD and ECCC, and gives the address of a recorded double error of
    /// the flash ECC when no other cause of the interrupt is flagged (SPH-CHIP-L4-035, SPH-PORT-108).
    fn nmi_report(&mut self) -> Option<u32> {
        let eccr = FLASH_ECCR.read();
        let address = report_address(eccr, RCC_CIFR.read(), SYSCFG_CFGR2.read());
        FLASH_ECCR.write(eccr_clear(eccr));
        address
    }

    fn alarm_irq(&self) -> u8 {
        ALARM_IRQ
    }

    /// Resets the peripherals of the tasks, enables their clocks and their kernel clocks, sets their
    /// pins, then records the pins of each GPIO port of a task (SPH-CHIP-L4-006, SPH-CHIP-L4-022,
    /// SPH-PORT-063). The chip layer claims no DMA isolation, so the region records add nothing.
    fn prepare_peripherals(&mut self, _regions: &[RegionEntry]) {
        configure_task_peripherals(self.restarts.peripherals);
        if !configure_kernel_clocks(self.restarts.peripherals) {
            enter_safe_state(self.safe.controlled, self.safe.stops, &[]);
        }
        self.ports = record_ports(self.restarts.peripherals);
    }

    /// The STM32L431 runs the system on its one Cortex-M4 core.
    fn core(&self) -> u8 {
        0
    }

    fn now_us(&mut self) -> u64 {
        self.clock.update(TIM_CNT.read())
    }

    /// Reads the 96-bit unique device ID; the emulated machine has none (SPH-CHIP-L4-019, SPH-CHIP-L4-020).
    fn device_id(&mut self) -> Option<DeviceId> {
        if !has_device_id(self.variant) {
            return None;
        }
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
        // A compare value that the counter passed before the write fires at once (SPH-CHIP-L4-017).
        if passed(count, TIM_CNT.read(), delta) {
            TIM_EGR.write(CC1);
        }
    }

    fn enter_safe_state(&mut self, secrets: &[RegionEntry]) {
        enter_safe_state(self.safe.controlled, self.safe.stops, secrets)
    }

    /// The chip layer gives no line of a shared interrupt controller to a task, so an interrupt of a
    /// task needs no acknowledge here (SPH-SHIM-027).
    fn acknowledge(&mut self, _irq: u8) {}

    /// Resets each peripheral that a restart of `task` resets, and sets its clock and its pins again.
    /// For a GPIO port it puts back only the pins that the task holds (SPH-CHIP-L4-028, SPH-SUP-011).
    fn reset_peripherals(&mut self, task: TaskIndex) {
        let Some(indices) = self.restarts.resets.get(task.as_usize()) else {
            return;
        };
        for index in indices.iter() {
            let index = usize::from(*index);
            let Some(peripheral) = self.restarts.peripherals.get(index) else {
                continue;
            };
            let action = restart_action(peripheral);
            if let RestartAction::Reset = action {
                reset_peripheral(peripheral);
            }
            if let RestartAction::RestorePins(port) = action {
                self.restore_held_pins(index, port);
            }
        }
    }
}

impl<P: Processor> Stm32l4<P> {
    /// Puts back the pins that the owner of peripheral `index`, the GPIO port of index `port`, holds.
    fn restore_held_pins(&self, index: usize, port: u8) {
        // A port of the chip has 16 pins, so the held pins are the low 16 bits (SPH-BLD-033).
        let held = self.restarts.held.get(index).copied().unwrap_or(0);
        let held = u16::try_from(held & u64::from(u16::MAX)).unwrap_or(0);
        let (Some(registers), Some(saved)) = (port_at(port), self.ports.get(usize::from(port)))
        else {
            return;
        };
        restore_port(&registers, saved, held);
    }
}
