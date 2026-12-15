// @relation(SPH-CHIP-RP2350-003, SPH-CHIP-RP2350-004, SPH-CHIP-RP2350-005, SPH-CHIP-RP2350-006, SPH-CHIP-RP2350-007, SPH-CHIP-RP2350-008, SPH-CHIP-RP2350-009, SPH-CHIP-RP2350-011, SPH-CHIP-RP2350-013, SPH-CHIP-RP2350-014, SPH-CHIP-RP2350-015, SPH-CHIP-RP2350-016, SPH-CHIP-RP2350-017, SPH-CHIP-RP2350-018, SPH-CHIP-RP2350-020, SPH-CHIP-RP2350-021, SPH-CHIP-RP2350-023, SPH-MC-005, SPH-MC-006, SPH-MC-032, SPH-PORT-059, SPH-PORT-060, SPH-PORT-061, SPH-PORT-063, SPH-PORT-064, SPH-SUP-011, SPH-CHIP-RP2350-024, SPH-CHIP-RP2350-025, SPH-CHIP-RP2350-026, SPH-PORT-096, SPH-PORT-097, SPH-PORT-098, SPH-PORT-091, SPH-PORT-100, SPH-PORT-085, SPH-PORT-099, SPH-STK-054, SPH-CHIP-RP2350-028, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The register access of the chip layer for the RP2350. Each address and field is from the RP2350
//! datasheet: SIO (3.1), PSM (7.4), RESETS (7.5), CLOCKS (8.1), XOSC (8.2), the tick generators
//! (8.5), the PLLs (8.6), ACCESSCTRL (10.6), TIMER0 and TIMER1 (12.8), IO_BANK0 and PADS_BANK0 (9),
//! and the launch sequence of core 1 in the boot ROM (5.3). Each register is a constant that the
//! compiler checks, and each register that the layer selects at run time comes from a constant array
//! (SPH-PORT-096).

use crate::access::{ENDPOINTS, access_word};
use crate::boot::IMAGE_DEF;
use crate::clock::{ALARM_IRQ, CLOCK_ENABLES, CLOCK_ENABLES_OFFSET, alarm_target, ticks_per_us};
use crate::cores::{
    COPY_ATTEMPTS, CORE1_ALARM_IRQ, DOORBELL_IRQ, LAUNCH_STEPS, doorbell_source, launch_words,
    next_launch_step, offsets_agree,
};
use crate::device_id::{CHIPID_WORDS, CORE1_DEVICE_ID, device_id_of};
use crate::domain::{FORCE_CORE_NS, LOCK, LOCK_CORE1, PASSWORD};
use crate::identity::{SYSINFO_BASE, is_rp2350};
use crate::mechanisms::SAFETY_MECHANISMS;
use crate::peripherals::{TaskPeripheral, reset_mask};
use crate::pins::{ControlledPin, PAD_ISO, Stop, pad_word};
use crate::pll::{PllSetting, sys_setting, usb_setting};
use crate::ram::{SRAM_BANKS, TESTED_RAM, open_to_core0};
use crate::registers::{Areas, reg};
use crate::safe::{SAFE_STATE_ENTERED, safe_state_resets};
use crate::selftest::SELF_TEST_STEPS;
use crate::start::{AccessRegisters, StartSteps, set_domain, start_in_domain};
use core::marker::PhantomData;
use core::sync::atomic::{AtomicU32, Ordering};
use hs_sophron_register::{Register, RegisterArray};
use hs_sophron_shim_core::{
    AfterRamTest, Area, Chip, Mechanism, Processor, Ram, RamAccess, RamFault, RamPass, RamPlan,
    SafeStateSteps, SelfTestStep, apply_safe_state, start_up_ram_test, test_rams,
};
use hs_sophron_table::RegionEntry;
use hs_sophron_task::{DeviceId, TaskIndex};

/// SYSINFO_CHIP_ID (RP2350 datasheet, section 12.15.1, table 1425).
const SYSINFO_CHIP_ID: Register<u32> = reg::<SYSINFO_BASE, 0x000>();

const SIO: usize = 0xd000_0000;
const SIO_GPIO_OUT_SET: Register<u32> = reg::<SIO, 0x018>();
const SIO_GPIO_HI_OUT_SET: Register<u32> = reg::<SIO, 0x01c>();
const SIO_GPIO_OUT_CLR: Register<u32> = reg::<SIO, 0x020>();
const SIO_GPIO_HI_OUT_CLR: Register<u32> = reg::<SIO, 0x024>();
const SIO_GPIO_OE_SET: Register<u32> = reg::<SIO, 0x038>();
const SIO_GPIO_HI_OE_SET: Register<u32> = reg::<SIO, 0x03c>();

const RESETS: usize = 0x4002_0000;
/// RESET through its set and clear aliases, and RESET_DONE.
const RESETS_RESET_SET: Register<u32> = reg::<RESETS, 0x2000>();
const RESETS_RESET_CLR: Register<u32> = reg::<RESETS, 0x3000>();
const RESETS_RESET_DONE: Register<u32> = reg::<RESETS, 0x008>();
const RESET_TIMER0: u32 = 1 << 23;
const RESET_PLL_USB: u32 = 1 << 15;
const RESET_PLL_SYS: u32 = 1 << 14;
const RESET_PADS_BANK0: u32 = 1 << 9;
const RESET_IO_BANK0: u32 = 1 << 6;

/// GPIO0_CTRL to GPIO47_CTRL of IO_BANK0, at a stride of 8 bytes (RP2350 datasheet, section 9).
const GPIO_CTRL: RegisterArray<u32> = RegisterArray::new::<Areas, 0x4002_8000, 0x004, 8, 48>();
/// GPIO0 to GPIO47 of PADS_BANK0.
const PADS: RegisterArray<u32> = RegisterArray::new::<Areas, 0x4003_8000, 0x004, 4, 48>();
/// GPIOn_CTRL FUNCSEL: SIO (F5).
const FUNCSEL_SIO: u32 = 5;

const CLOCKS: usize = 0x4001_0000;
const CLK_REF_CTRL: Register<u32> = reg::<CLOCKS, 0x030>();
const CLK_REF_DIV: Register<u32> = reg::<CLOCKS, 0x034>();
const CLK_REF_SELECTED: Register<u32> = reg::<CLOCKS, 0x038>();
const CLK_SYS_CTRL: Register<u32> = reg::<CLOCKS, 0x03c>();
const CLK_SYS_DIV: Register<u32> = reg::<CLOCKS, 0x040>();
const CLK_SYS_SELECTED: Register<u32> = reg::<CLOCKS, 0x044>();
/// CLK_SYS_CTRL SRC: the auxiliary source; AUXSRC 0 is PLL_SYS.
const CLK_SYS_SRC_AUX: u32 = 1;
/// CLK_SYS_SELECTED: clk_ref in bit 0, the auxiliary source in bit 1.
const CLK_SYS_SELECTED_REF: u32 = 1;
const CLK_SYS_SELECTED_AUX: u32 = 2;
const CLK_USB_CTRL: Register<u32> = reg::<CLOCKS, 0x060>();
const CLK_USB_DIV: Register<u32> = reg::<CLOCKS, 0x064>();
/// CLK_USB_CTRL AUXSRC clksrc_pll_usb.
const CLK_USB_AUXSRC_PLL_USB: u32 = 0;
/// The ENABLE bit of a clock generator without a glitchless multiplexer, and ENABLED as the
/// generator reports it.
const GENERATOR_ENABLE: u32 = 1 << 11;
const GENERATOR_ENABLED: u32 = 1 << 28;
/// CLK_SYS_RESUS_CTRL: the resuscitation of a stopped clk_sys, off, so that it does not switch
/// clk_sys behind the chip layer.
const CLK_SYS_RESUS_CTRL: Register<u32> = reg::<CLOCKS, 0x084>();
/// WAKE_EN0, WAKE_EN1, SLEEP_EN0 and SLEEP_EN1 (SPH-CHIP-RP2350-028).
const CLOCK_ENABLE_REGISTERS: RegisterArray<u32> =
    RegisterArray::new::<Areas, CLOCKS, CLOCK_ENABLES_OFFSET, 4, { CLOCK_ENABLES.len() }>();
/// A divider of 1 in the INT field of a clock divider register.
const DIVIDE_BY_ONE: u32 = 1 << 16;
const CLK_PERI_CTRL: Register<u32> = reg::<CLOCKS, 0x048>();
const CLK_PERI_DIV: Register<u32> = reg::<CLOCKS, 0x04c>();
/// CLK_PERI_CTRL AUXSRC xosc_clksrc, so that clk_peri does not depend on clk_sys
/// (SPH-CHIP-RP2350-003).
const CLK_PERI_AUXSRC_XOSC: u32 = 4 << 5;
/// CLK_PERI_CTRL AUXSRC clksrc_pll_usb: 48 MHz while the USB clocks run (SPH-CHIP-RP2350-011).
const CLK_PERI_AUXSRC_PLL_USB: u32 = 2 << 5;
/// CLK_REF_CTRL SRC xosc_clksrc.
const CLK_REF_SRC_XOSC: u32 = 2;

const XOSC: usize = 0x4004_8000;
const XOSC_CTRL: Register<u32> = reg::<XOSC, 0x000>();
const XOSC_STATUS: Register<u32> = reg::<XOSC, 0x004>();
const XOSC_STARTUP: Register<u32> = reg::<XOSC, 0x00c>();
/// XOSC_CTRL: ENABLE and FREQ_RANGE 1_15MHZ.
const XOSC_ENABLE_1_15MHZ: u32 = (0xfab << 12) | 0xaa0;
const XOSC_STABLE: u32 = 1 << 31;
/// About 1 ms of a 12 MHz crystal, in units of 256 periods.
const XOSC_STARTUP_DELAY: u32 = 47;

/// The registers of a PLL: CS, PWR, FBDIV_INT and PRIM, and the clear alias of PWR (RP2350
/// datasheet, section 8.6.5).
#[derive(Clone, Copy)]
struct Pll {
    cs: Register<u32>,
    pwr: Register<u32>,
    pwr_clear: Register<u32>,
    fbdiv_int: Register<u32>,
    prim: Register<u32>,
}

/// Gives the registers of the PLL at `BASE`.
const fn pll<const BASE: usize>() -> Pll {
    Pll {
        cs: reg::<BASE, 0x000>(),
        pwr: reg::<BASE, 0x004>(),
        pwr_clear: reg::<BASE, 0x3004>(),
        fbdiv_int: reg::<BASE, 0x008>(),
        prim: reg::<BASE, 0x00c>(),
    }
}

const PLL_SYS: Pll = pll::<0x4005_0000>();
const PLL_USB: Pll = pll::<0x4005_8000>();
/// CLK_SYS_CTRL through its clear alias.
const CLK_SYS_CTRL_CLEAR: Register<u32> = reg::<CLOCKS, 0x303c>();
/// PLL CS: LOCK, and REFDIV 1.
const PLL_LOCK: u32 = 1 << 31;
const PLL_REFDIV_1: u32 = 1;
/// PLL PWR: PD and VCOPD, which power the VCO, and POSTDIVPD, which powers the post dividers.
const PLL_PWR_VCO: u32 = (1 << 5) | 1;
const PLL_PWR_POSTDIV: u32 = 1 << 3;

const TICKS: usize = 0x4010_8000;
const TICKS_TIMER0_CTRL: Register<u32> = reg::<TICKS, 0x018>();
const TICKS_TIMER0_CYCLES: Register<u32> = reg::<TICKS, 0x01c>();
const TICKS_TIMER1_CTRL: Register<u32> = reg::<TICKS, 0x024>();
const TICKS_TIMER1_CYCLES: Register<u32> = reg::<TICKS, 0x028>();
const RESET_TIMER1: u32 = 1 << 24;

/// The mirror at 0xd0020000 of the Non-secure bank of the SIO, through which Secure core 0 reaches
/// the mailbox and the doorbells of core 1 under FORCE_CORE_NS (RP2350 datasheet, section 3.1.1).
const NS_MIRROR: usize = 0xd002_0000;
const NS_MIRROR_FIFO_ST: Register<u32> = reg::<NS_MIRROR, 0x050>();
const NS_MIRROR_FIFO_WR: Register<u32> = reg::<NS_MIRROR, 0x054>();
const NS_MIRROR_FIFO_RD: Register<u32> = reg::<NS_MIRROR, 0x058>();
const NS_MIRROR_DOORBELL_IN_CLR: Register<u32> = reg::<NS_MIRROR, 0x18c>();
/// FIFO_ST: VLD, the receive FIFO holds a word; RDY, the send FIFO has space.
const FIFO_VLD: u32 = 1;
const FIFO_RDY: u32 = 1 << 1;
/// The doorbell bits of DOORBELL_IN.
const DOORBELL_BITS: u32 = 0xff;

/// PSM_FRCE_OFF and its set and clear aliases, and PSM_DONE: PROC1 holds core 1 in reset (RP2350
/// datasheet, section 7.4).
const PSM: usize = 0x4001_8000;
const PSM_FRCE_OFF_SET: Register<u32> = reg::<PSM, 0x2004>();
const PSM_FRCE_OFF_CLR: Register<u32> = reg::<PSM, 0x3004>();
const PSM_DONE: Register<u32> = reg::<PSM, 0x000c>();
const PSM_PROC1: u32 = 1 << 24;

/// OTP ARCHSEL and ARCHSEL_STATUS: bit 0 selects RISC-V for core 0, bit 1 for core 1; a core samples
/// its bit when its reset ends (RP2350 datasheet, section 3.9).
const OTP: usize = 0x4012_0000;
const OTP_ARCHSEL: Register<u32> = reg::<OTP, 0x158>();
const OTP_ARCHSEL_STATUS: Register<u32> = reg::<OTP, 0x15c>();
const ARCHSEL_CORE0: u32 = 1;
const ARCHSEL_CORE1: u32 = 1 << 1;
/// The Secure mailbox of the SIO, where the boot ROM of a RISC-V core 1 pushes its first word.
const SIO_FIFO_ST: Register<u32> = reg::<SIO, 0x050>();
const SIO_FIFO_RD: Register<u32> = reg::<SIO, 0x058>();

/// The registers of a timer. TIMER0 and TIMER1 have one register set at their own base (RP2350
/// datasheet, section 12.8.5).
#[derive(Clone, Copy)]
struct Timer {
    timehw: Register<u32>,
    timelw: Register<u32>,
    alarm0: Register<u32>,
    armed: Register<u32>,
    timerawh: Register<u32>,
    timerawl: Register<u32>,
    source: Register<u32>,
    intr: Register<u32>,
    inte: Register<u32>,
    intf: Register<u32>,
}

/// Gives the registers of the timer at `BASE`.
const fn timer_at<const BASE: usize>() -> Timer {
    Timer {
        timehw: reg::<BASE, 0x000>(),
        timelw: reg::<BASE, 0x004>(),
        alarm0: reg::<BASE, 0x010>(),
        armed: reg::<BASE, 0x020>(),
        timerawh: reg::<BASE, 0x024>(),
        timerawl: reg::<BASE, 0x028>(),
        source: reg::<BASE, 0x038>(),
        intr: reg::<BASE, 0x03c>(),
        inte: reg::<BASE, 0x040>(),
        intf: reg::<BASE, 0x044>(),
    }
}

const TIMER0: Timer = timer_at::<0x400b_0000>();
const TIMER1: Timer = timer_at::<0x400b_8000>();

/// The registers of ACCESSCTRL, from ACCESSCTRL_LOCK at offset 0 to CLOCKS at offset 0x0c0 (RP2350
/// datasheet, section 10.6). An offset is a multiple of four, and selects its register.
const ACCESSCTRL: RegisterArray<u32> = RegisterArray::new::<Areas, 0x4006_0000, 0, 4, 49>();

/// The bound of each wait for a status of the hardware. A status that does not come leaves the
/// boot to continue; the time base then does not run, and the shim core faults no task for it.
const WAIT_BOUND: u32 = 100_000;

/// Gives the register of ACCESSCTRL at `offset`, or `None` for an offset that is not a register of
/// it.
fn accessctrl(offset: u32) -> Option<Register<u32>> {
    let aligned = offset.is_multiple_of(4);
    let Ok(index) = usize::try_from(offset.checked_div(4).unwrap_or(u32::MAX)) else {
        return None;
    };
    if !aligned {
        return None;
    }
    ACCESSCTRL.get(index)
}

/// Reads the initial stack pointer and the entry, the first two words of the kernel image of core 1
/// at `image`, in the flash memory.
fn image_words(image: u32) -> [u32; 2] {
    let first = core::ptr::with_exposed_provenance::<[u32; 2]>(usize::try_from(image).unwrap_or(0));
    // SAFETY: `image` is the base of the kernel image of core 1, which the build tool places in the
    // execute-in-place window of the flash memory, aligned to its vector table; no code writes it.
    unsafe { first.read_volatile() }
}

/// Writes the word `value` at `address` of SRAM8, while core 1 is held in reset.
fn write_memory(address: u32, value: u32) {
    let word = core::ptr::with_exposed_provenance_mut::<u32>(usize::try_from(address).unwrap_or(0));
    // SAFETY: each caller gives a word-aligned address of SRAM8, which holds only the cells and the
    // rings of two cores; no Rust reference points into it, and core 1 is held in reset.
    unsafe { word.write_volatile(value) }
}

/// Gives the register at `index` of `array`, or `None` for an index past its count.
fn element(array: RegisterArray<u32>, index: u32) -> Option<Register<u32>> {
    let Ok(index) = usize::try_from(index) else {
        return None;
    };
    array.get(index)
}

/// Waits a bounded time until `(register.read() & mask) == value`. Gives false when the status does
/// not come within the bound.
fn wait_for(register: Register<u32>, mask: u32, value: u32) -> bool {
    for _ in 0..WAIT_BOUND {
        if register.read() & mask == value {
            return true;
        }
    }
    false
}

fn unreset(bits: u32) {
    RESETS_RESET_CLR.write(bits);
    let _ = wait_for(RESETS_RESET_DONE, bits, bits);
}

/// Sets the control register and then the pad register of a pin of the bank.
fn set_pin(pin: u32, control: u32, pad: u32) {
    if let Some(register) = element(GPIO_CTRL, pin) {
        register.write(control);
    }
    set_pad(pin, pad);
}

/// Sets the pad register of a pin of the bank.
fn set_pad(pin: u32, pad: u32) {
    if let Some(register) = element(PADS, pin) {
        register.write(pad);
    }
}

/// Gives the SIO register of a pin of the bank, and the bit of the pin in it: the low register for
/// GPIO0 to GPIO31, the high register for GPIO32 to GPIO47.
fn sio(low: Register<u32>, high: Register<u32>, pin: u32) -> (Register<u32>, u32) {
    let Some(bit) = 1_u32.checked_shl(pin) else {
        return (high, 1_u32.checked_shl(pin.saturating_sub(32)).unwrap_or(0));
    };
    (low, bit)
}

/// Drives each controlled pin to its inactive level through the SIO, sets its pad with its pull and
/// no isolation, and then selects the SIO function (SPH-CHIP-RP2350-008). The level and the pull are
/// set before the pin becomes an output.
fn pins_inactive(pins: &[ControlledPin]) {
    unreset(RESET_IO_BANK0 | RESET_PADS_BANK0);
    for controlled in pins {
        let (register, bit) = if controlled.high {
            sio(SIO_GPIO_OUT_SET, SIO_GPIO_HI_OUT_SET, controlled.pin)
        } else {
            sio(SIO_GPIO_OUT_CLR, SIO_GPIO_HI_OUT_CLR, controlled.pin)
        };
        register.write(bit);
        let (enable, bit) = sio(SIO_GPIO_OE_SET, SIO_GPIO_HI_OE_SET, controlled.pin);
        enable.write(bit);
        set_pin(controlled.pin, FUNCSEL_SIO, controlled.pad & !PAD_ISO);
    }
}

/// Writes the reset value of each clock enable, starts the crystal, runs clk_ref and clk_sys from
/// it, stops clk_usb, gives clk_peri the crystal, gives TIMER0 a tick of 1 µs, and starts TIMER0 from
/// zero (SPH-CHIP-RP2350-003, SPH-CHIP-RP2350-028).
///
/// The clocks at entry are whatever the last boot left: a reset of the processor resets neither
/// CLOCKS nor RESETS, and a boot through BOOTSEL runs clk_sys from PLL_USB. So clk_sys moves to
/// clk_ref, and clk_ref to the crystal, before any PLL changes; no PLL then drives a running clock.
fn configure_clocks(crystal_hz: u32) {
    // Earlier code can leave a clock gated in the wake or the SLEEP state (SPH-CHIP-RP2350-028).
    for (index, value) in CLOCK_ENABLES.into_iter().enumerate() {
        if let Some(register) = CLOCK_ENABLE_REGISTERS.get(index) {
            register.write(value);
        }
    }
    CLK_SYS_RESUS_CTRL.write(0);
    if XOSC_STATUS.read() & XOSC_STABLE == 0 {
        XOSC_CTRL.write(XOSC_ENABLE_1_15MHZ);
        XOSC_STARTUP.write(XOSC_STARTUP_DELAY);
        let _ = wait_for(XOSC_STATUS, XOSC_STABLE, XOSC_STABLE);
    }
    CLK_SYS_CTRL_CLEAR.write(CLK_SYS_SRC_AUX);
    let _ = wait_for(CLK_SYS_SELECTED, 0x3, CLK_SYS_SELECTED_REF);
    CLK_REF_DIV.write(DIVIDE_BY_ONE);
    CLK_REF_CTRL.write(CLK_REF_SRC_XOSC);
    let selected = 1_u32.checked_shl(CLK_REF_SRC_XOSC).unwrap_or(0);
    let _ = wait_for(CLK_REF_SELECTED, selected, selected);
    stop_generator(CLK_USB_CTRL);
    start_generator(CLK_PERI_CTRL, CLK_PERI_DIV, CLK_PERI_AUXSRC_XOSC);
    TICKS_TIMER0_CTRL.write(0);
    TICKS_TIMER0_CYCLES.write(ticks_per_us(crystal_hz).unwrap_or(12));
    TICKS_TIMER0_CTRL.write(1);
    RESETS_RESET_SET.write(RESET_TIMER0);
    unreset(RESET_TIMER0);
    TIMER0.source.write(0);
}

/// Disarms alarm 0 of `timer` and enables its interrupt.
fn start_alarm(timer: Timer) {
    timer.armed.write(1);
    timer.intf.write(0);
    timer.intr.write(1);
    timer.inte.write(1);
}

/// Disarms alarm 0 of `timer` and disables its interrupt.
fn stop_alarm(timer: Timer) {
    timer.inte.write(0);
    timer.armed.write(1);
}

/// Reads the 64-bit time of `timer`. The high word is read before and after the low word, so a
/// carry between the two gives a second read.
fn timer_now(timer: Timer) -> u64 {
    for _ in 0..3 {
        let high = timer.timerawh.read();
        let low = timer.timerawl.read();
        if timer.timerawh.read() == high {
            return (u64::from(high) << 32) | u64::from(low);
        }
    }
    u64::from(timer.timerawh.read()) << 32
}

/// Disarms alarm 0 of `timer` and clears its interrupt, then arms it for `at_us`. When the time
/// passes before the alarm is armed, the forced interrupt gives the trap at once.
fn set_timer_alarm(timer: Timer, at_us: Option<u64>) {
    timer.armed.write(1);
    timer.intf.write(0);
    timer.intr.write(1);
    let Some(at_us) = at_us else {
        return;
    };
    let (target, low) = alarm_target(timer_now(timer), at_us);
    timer.alarm0.write(low);
    let armed = timer.armed.read() & 1 != 0;
    if armed && timer_now(timer) >= target {
        timer.intf.write(1);
    }
}

/// Stops a clock generator that has no glitchless multiplexer, and waits until it reports that it
/// stopped.
fn stop_generator(control: Register<u32>) {
    control.write(0);
    let _ = wait_for(control, GENERATOR_ENABLED, 0);
}

/// Starts a clock generator that has no glitchless multiplexer from `source`, with a divider of 1.
/// The generator stops first, so that its auxiliary multiplexer changes while it gives no clock.
fn start_generator(control: Register<u32>, divider: Register<u32>, source: u32) -> bool {
    stop_generator(control);
    divider.write(DIVIDE_BY_ONE);
    control.write(source);
    control.write(source | GENERATOR_ENABLE);
    wait_for(control, GENERATOR_ENABLED, GENERATOR_ENABLED)
}

/// Starts a PLL from the crystal with `setting`, and gives false when it does not lock within the
/// bound (RP2350 datasheet, section 8.6.4). The post dividers are powered after the lock.
fn start_pll(pll: Pll, reset: u32, setting: PllSetting) -> bool {
    let locked = pll.cs.read() & PLL_LOCK != 0;
    let same = pll.fbdiv_int.read() == setting.feedback
        && pll.prim.read() == setting.prim()
        && pll.pwr.read() & (PLL_PWR_VCO | PLL_PWR_POSTDIV) == 0;
    if locked && same {
        return true;
    }
    RESETS_RESET_SET.write(reset);
    unreset(reset);
    pll.cs.write(PLL_REFDIV_1);
    pll.fbdiv_int.write(setting.feedback);
    pll.pwr_clear.write(PLL_PWR_VCO);
    if !wait_for(pll.cs, PLL_LOCK, PLL_LOCK) {
        return false;
    }
    pll.prim.write(setting.prim());
    pll.pwr_clear.write(PLL_PWR_POSTDIV);
    true
}

/// Runs clk_usb from PLL_USB and clk_sys from PLL_SYS (SPH-CHIP-RP2350-011). clk_sys moves to
/// clk_ref while its auxiliary source changes, so that it does not glitch (RP2350 datasheet,
/// section 8.1.3.2), and moves to PLL_SYS only after the lock. Gives false when a PLL does not lock
/// or a clock does not report its source; the caller enters the safe state.
fn start_usb_clocks(crystal_hz: u32) -> bool {
    let (Some(usb), Some(sys)) = (usb_setting(crystal_hz), sys_setting(crystal_hz)) else {
        return false;
    };
    if CLK_SYS_SELECTED.read() & 0x3 != CLK_SYS_SELECTED_REF {
        return false;
    }
    if !start_pll(PLL_USB, RESET_PLL_USB, usb) || !start_pll(PLL_SYS, RESET_PLL_SYS, sys) {
        return false;
    }
    if !start_generator(CLK_USB_CTRL, CLK_USB_DIV, CLK_USB_AUXSRC_PLL_USB) {
        return false;
    }
    if !start_generator(CLK_PERI_CTRL, CLK_PERI_DIV, CLK_PERI_AUXSRC_PLL_USB) {
        return false;
    }
    CLK_SYS_CTRL.write(0);
    CLK_SYS_DIV.write(DIVIDE_BY_ONE);
    CLK_SYS_CTRL.write(CLK_SYS_SRC_AUX);
    wait_for(CLK_SYS_SELECTED, 0x3, CLK_SYS_SELECTED_AUX)
}

/// The first code after reset: the controlled pins of the board inactive, then the clocks
/// (SPH-CHIP-RP2350-008, SPH-CHIP-RP2350-003). The peripherals of the tasks are prepared when the
/// shim core boots (SPH-PORT-063). The start-up tests follow, with [`start_up`].
pub fn reset(controlled: &[ControlledPin], crystal_hz: u32) {
    pins_inactive(controlled);
    configure_clocks(crystal_hz);
}

/// The start-up tests of the chip layer on core 0, after [`reset`] and before the reset code copies
/// the kernel data (SPH-STK-054). The identity of the chip is checked first (SPH-PORT-099). Core 1
/// is then held in reset, so that no code of core 1 uses the SRAM, and each word of the SRAM gets
/// March C- (SPH-PORT-085), with the stack of the reset handler at `stack_top`. Core 1 stays in
/// reset until core 0 starts it (SPH-CHIP-RP2350-017). `K` continues the reset, or commands the safe
/// state on a failure.
pub fn start_up<P: Processor, K: AfterRamTest>(stack_top: u32) -> ! {
    if !is_rp2350(P::identity(), SYSINFO_CHIP_ID.read()) {
        K::failed()
    }
    stop_core1();
    open_sram_to_core0();
    start_up_ram_test::<P, Rp2350Ram, K>(stack_top)
}

/// Opens each SRAM bank to Secure privileged code of core 0, which the domain of core 1 of an
/// earlier run can have closed (SPH-PORT-085).
fn open_sram_to_core0() {
    for bank in 0..SRAM_BANKS {
        let mut access = Accessctrl;
        let (offset, _) = open_to_core0(bank, 0);
        let (_, value) = open_to_core0(bank, access.read(offset));
        access.write(offset, value);
    }
}

/// The RAM of the start-up test: 32-bit words of SRAM0 to SRAM9.
struct Rp2350Ram;

impl RamPlan for Rp2350Ram {
    fn test(pass: RamPass, window: Ram) -> Result<(), RamFault> {
        test_rams(&TESTED_RAM, window, pass, &mut Word32)
    }
}

/// The 32-bit access of a word of the SRAM.
struct Word32;

impl RamAccess for Word32 {
    const WIDTH: u32 = 4;
    const ONES: u64 = 0xFFFF_FFFF;

    fn write(&mut self, address: u32, ones: bool) {
        let value = if ones { u32::MAX } else { 0 };
        // SAFETY: the start-up test gives an aligned word of the SRAM, which the chip maps. No Rust
        // value lives in the word: the kernel data is not yet copied, core 1 is held in reset, and
        // the stack of the test is outside the part that the pass tests.
        unsafe { ram_word(address).write_volatile(value) }
    }

    fn read(&mut self, address: u32) -> u64 {
        // SAFETY: as for `write`.
        u64::from(unsafe { ram_word(address).read_volatile() })
    }
}

/// The word of the SRAM at `address`.
fn ram_word(address: u32) -> *mut u32 {
    core::ptr::with_exposed_provenance_mut(usize::try_from(address).unwrap_or(0))
}

/// Releases a peripheral of a task from reset and gives each of its pins its function and pad. A
/// window of control registers gets the pull-up and no isolation on each of its pins, and keeps its
/// control registers, which the task drives (SPH-CHIP-RP2350-006).
fn prepare_peripheral(peripheral: &TaskPeripheral) {
    if let Some(first) = peripheral.window {
        unreset(RESET_IO_BANK0 | RESET_PADS_BANK0);
        let first = u32::from(first);
        for pin in first..first.saturating_add(4) {
            set_pad(pin, pad_word("up").unwrap_or(0));
        }
        return;
    }
    if peripheral.reset != 0 {
        RESETS_RESET_SET.write(peripheral.reset);
        unreset(peripheral.reset);
    }
    for function in peripheral.pins {
        let pad = if function.pull_up {
            pad_word("up")
        } else {
            pad_word("none")
        };
        set_pin(
            u32::from(function.pin),
            u32::from(function.function),
            pad.unwrap_or(0),
        );
    }
}

/// Opens each peripheral that a device region of the image table names to Secure unprivileged code,
/// closes each other, and locks ACCESSCTRL for core 1 (SPH-CHIP-RP2350-005).
fn open_peripherals(regions: &[RegionEntry]) {
    for endpoint in ENDPOINTS {
        if let Some(register) = accessctrl(endpoint.offset) {
            register.write(access_word(endpoint, register.read(), regions));
        }
    }
    if let Some(lock) = accessctrl(LOCK) {
        lock.write(PASSWORD | LOCK_CORE1);
    }
}

/// Holds core 1 in reset through the power-on state machine, and waits a bounded time until it
/// reports the reset (SPH-CHIP-RP2350-017). A core 1 that never started is held in reset too.
fn stop_core1() {
    PSM_FRCE_OFF_SET.write(PSM_PROC1);
    let _ = wait_for(PSM_DONE, PSM_PROC1, 0);
}

/// Starts the tick generator of TIMER1 with the divider of TIMER0, releases TIMER1 from reset, and
/// copies the count of TIMER0 into it. Gives false when the two counts differ by more than
/// [`TIME_OFFSET_US`] after each attempt (SPH-CHIP-RP2350-016). Both tick generators run from
/// clk_ref with one divider, so the two counts keep the offset of the copy (SPH-MC-014).
/// @relation(SPH-MC-014, SPH-CHIP-RP2350-016, scope=function, role=Implements)
fn start_core1_time() -> bool {
    TICKS_TIMER1_CTRL.write(0);
    TICKS_TIMER1_CYCLES.write(TICKS_TIMER0_CYCLES.read());
    TICKS_TIMER1_CTRL.write(1);
    RESETS_RESET_SET.write(RESET_TIMER1);
    unreset(RESET_TIMER1);
    TIMER1.source.write(0);
    for _ in 0..COPY_ATTEMPTS {
        let now = timer_now(TIMER0);
        // TIMELW holds the low word until the write of TIMEHW loads both.
        TIMER1
            .timelw
            .write(u32::try_from(now & u64::from(u32::MAX)).unwrap_or(0));
        TIMER1.timehw.write(u32::try_from(now >> 32).unwrap_or(0));
        let before = timer_now(TIMER0);
        let copied = timer_now(TIMER1);
        let after = timer_now(TIMER0);
        if offsets_agree(before, copied, after) {
            return true;
        }
    }
    false
}

/// The registers of ACCESSCTRL, at their offsets from its base.
struct Accessctrl;

impl AccessRegisters for Accessctrl {
    /// Reads the register at `offset`. An offset that is not a register of ACCESSCTRL reads as zero,
    /// which no read-back accepts (SPH-MC-022).
    fn read(&mut self, offset: u32) -> u32 {
        let Some(register) = accessctrl(offset) else {
            return 0;
        };
        register.read()
    }

    fn write(&mut self, offset: u32, value: u32) {
        if let Some(register) = accessctrl(offset) {
            register.write(value);
        }
    }
}

/// The register access of each step of the start of an Arm core 1, in the order of
/// [`start_in_domain`] (SPH-MC-022, SPH-CHIP-RP2350-013, SPH-CHIP-RP2350-014).
struct ArmStart<P: Processor> {
    image: u32,
    controlled: &'static [ControlledPin],
    stops: &'static [Stop],
    processor: PhantomData<P>,
}

impl<P: Processor> AccessRegisters for ArmStart<P> {
    fn read(&mut self, offset: u32) -> u32 {
        Accessctrl.read(offset)
    }

    fn write(&mut self, offset: u32, value: u32) {
        Accessctrl.write(offset, value);
    }
}

impl<P: Processor> StartSteps for ArmStart<P> {
    /// Releases core 1, checks that it runs Arm (SPH-CHIP-RP2350-020), and launches its kernel.
    fn release(&mut self) -> bool {
        if !release_core1() || OTP_ARCHSEL_STATUS.read() & ARCHSEL_CORE1 != 0 {
            return false;
        }
        launch_core1::<P>(core1_launch_words(self.image, false))
    }

    fn enter_safe_state(&mut self) {
        enter_safe_state(self.controlled, self.stops, &[])
    }
}

/// Sends one word to core 1 through the Non-secure mailbox, and gives the word that core 1 echoes,
/// or `None` when the mailbox does not answer within the bound (SPH-CHIP-RP2350-014).
fn exchange<P: Processor>(word: u32) -> Option<u32> {
    if word == 0 {
        // The boot ROM of core 1 discards what the mailbox holds when it receives 0.
        for _ in 0..8 {
            if NS_MIRROR_FIFO_ST.read() & FIFO_VLD == 0 {
                break;
            }
            let _ = NS_MIRROR_FIFO_RD.read();
        }
        P::send_event();
    }
    if !wait_for(NS_MIRROR_FIFO_ST, FIFO_RDY, FIFO_RDY) {
        return None;
    }
    NS_MIRROR_FIFO_WR.write(word);
    P::send_event();
    if !wait_for(NS_MIRROR_FIFO_ST, FIFO_VLD, FIFO_VLD) {
        return None;
    }
    Some(NS_MIRROR_FIFO_RD.read())
}

/// Gives the launch sequence of the boot ROM for the kernel of core 1 at `image`. The first two words
/// of the image are the initial stack pointer and the entry, on each architecture of core 1: the Arm
/// vector table holds them there, and the RISC-V kernel image begins with them. The vector table of
/// an Arm core 1 is the image itself; a RISC-V core 1 sets its own trap vector, so the boot ROM gets
/// the entry as mtvec (SPH-CHIP-RP2350-014, SPH-CHIP-RP2350-021).
fn core1_launch_words(image: u32, riscv: bool) -> [u32; 6] {
    let [stack, entry] = image_words(image);
    let vector = if riscv { entry } else { image };
    launch_words(vector, stack, entry)
}

/// Gives the launch sequence through the Non-secure mailbox within [`LAUNCH_STEPS`] steps. Gives
/// false when the sequence does not end (SPH-CHIP-RP2350-014).
fn launch_core1<P: Processor>(words: [u32; 6]) -> bool {
    let mut step = 0;
    for _ in 0..LAUNCH_STEPS {
        let Some(sent) = words.get(step).copied() else {
            return true;
        };
        let Some(received) = exchange::<P>(sent) else {
            return false;
        };
        step = next_launch_step(step, sent, received);
    }
    step >= words.len()
}

/// Releases core 1 from reset, and waits a bounded time until it reports the release.
fn release_core1() -> bool {
    PSM_FRCE_OFF_CLR.write(PSM_PROC1);
    wait_for(PSM_DONE, PSM_PROC1, PSM_PROC1)
}

/// Starts an Arm core 1: its domain is set, locked and read back before its release
/// (SPH-MC-022, SPH-CHIP-RP2350-013). A reset of core 0 keeps OTP ARCHSEL, so an earlier image can
/// leave core 1 on RISC-V; core 0 selects Arm for core 1 while it holds core 1 in reset, and checks
/// it after the release (SPH-CHIP-RP2350-020). A failed step enters the safe state.
fn start_arm_core1<P: Processor>(mut start: ArmStart<P>, regions: &[RegionEntry]) {
    let archsel = OTP_ARCHSEL.read();
    OTP_ARCHSEL.write(archsel & !(ARCHSEL_CORE0 | ARCHSEL_CORE1));
    start_in_domain(&mut start, regions);
}

/// Starts a RISC-V core 1 in the order of SPH-CHIP-RP2350-021: FORCE_CORE_NS clear, ARCHSEL bit 1,
/// the release, the check of ARCHSEL_STATUS, the first word of the boot ROM on the Secure mailbox,
/// and then the domain and the launch.
fn start_riscv_core1<P: Processor>(image: u32, regions: &[RegionEntry]) -> bool {
    Accessctrl.write(FORCE_CORE_NS, PASSWORD);
    let archsel = OTP_ARCHSEL.read();
    OTP_ARCHSEL.write((archsel & !ARCHSEL_CORE0) | ARCHSEL_CORE1);
    drain_secure_mailbox();
    if !release_core1() || OTP_ARCHSEL_STATUS.read() & ARCHSEL_CORE1 == 0 {
        return false;
    }
    if !wait_for(SIO_FIFO_ST, FIFO_VLD, FIFO_VLD) {
        return false;
    }
    let _ = SIO_FIFO_RD.read();
    set_domain(&mut Accessctrl, regions) && launch_core1::<P>(core1_launch_words(image, true))
}

/// Reads each word that the Secure mailbox holds, within a bound.
fn drain_secure_mailbox() {
    for _ in 0..8 {
        if SIO_FIFO_ST.read() & FIFO_VLD == 0 {
            return;
        }
        let _ = SIO_FIFO_RD.read();
    }
}

/// Starts each other core of `chip` in its domain: the time base of core 1, the domain, and the
/// launch. Gives false when a step fails; the caller enters the safe state before any task starts
/// (SPH-CHIP-RP2350-013, SPH-CHIP-RP2350-014, SPH-CHIP-RP2350-016). The start of an Arm core 1
/// enters the safe state itself.
fn start_other_cores<P: Processor>(chip: &Rp2350<P>, regions: &[RegionEntry]) -> bool {
    let vectors = chip.cores.images;
    let Some((1, image)) = vectors.first().copied() else {
        return vectors.is_empty();
    };
    if vectors.len() != 1 {
        return false;
    }
    stop_core1();
    clear_shared_memory();
    if !start_core1_time() {
        return false;
    }
    if chip.cores.core1_riscv {
        return start_riscv_core1::<P>(image, regions);
    }
    let start = ArmStart::<P> {
        image,
        controlled: chip.controlled,
        stops: chip.stops,
        processor: PhantomData,
    };
    start_arm_core1(start, regions);
    true
}

/// SRAM8, the memory of both cores (SPH-CHIP-RP2350-012).
const SHARED_MEMORY: u32 = 0x2008_0000;
const SHARED_MEMORY_BYTES: u32 = 0x1000;

/// Sets each byte of SRAM8 to zero while core 1 is held in reset, so that each cell and ring of two
/// cores starts from zero and not from the state of the last run (SPH-CHIP-RP2350-018).
fn clear_shared_memory() {
    for offset in (0..SHARED_MEMORY_BYTES).step_by(4) {
        write_memory(SHARED_MEMORY.saturating_add(offset), 0);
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

/// The steps of the safe state of core 0 of the RP2350: core 1 stopped, the controlled pins inactive
/// and the named peripherals held in reset, then the secret regions zero (SPH-PORT-100).
struct ChipSafeState<'board> {
    controlled: &'board [ControlledPin],
    stops: &'board [Stop],
}

impl SafeStateSteps for ChipSafeState<'_> {
    fn outputs_inactive(&mut self) {
        stop_core1();
        pins_inactive(self.controlled);
        RESETS_RESET_SET.write(safe_state_resets(self.stops));
    }

    fn zero_byte(&mut self, address: u32) {
        zero_secret_byte(address);
    }
}

/// The safe state: core 1 stopped, the controlled pins inactive, the named peripherals held in
/// reset, each byte of each region of `secrets` zero (SPH-PORT-100), the alarm disarmed, the
/// safe-state word written, and core 0 stopped. The caller disables interrupts
/// (SPH-CHIP-RP2350-009).
pub fn enter_safe_state(
    controlled: &[ControlledPin],
    stops: &[Stop],
    secrets: &[RegionEntry],
) -> ! {
    apply_safe_state(&mut ChipSafeState { controlled, stops }, secrets);
    stop_alarm(TIMER0);
    SOPHRON_SAFE_STATE.store(SAFE_STATE_ENTERED, Ordering::SeqCst);
    // HA-ALLOW(HA-BOUNDED-LOOP): the safe state does not end; a reset of the processor ends it.
    loop {
        core::hint::spin_loop();
    }
}

/// The safe-state word: zero while the system runs, `SAFE_STATE_ENTERED` in the safe state. A
/// debugger reads it at this symbol (SPH-CHIP-RP2350-009).
// SAFETY: no other item of the kernel image has this symbol name, which the bench recipe reads.
#[unsafe(no_mangle)]
pub static SOPHRON_SAFE_STATE: AtomicU32 = AtomicU32::new(0);

/// The boot block in the section that the kernel linker script places in the first 4 KiB of flash
/// (SPH-CHIP-RP2350-002, SPH-BLD-032).
// SAFETY: only this item of the kernel image is in the section `.sophron.boot_block`.
#[unsafe(link_section = ".sophron.boot_block")]
#[used]
static BOOT_BLOCK: [u32; 5] = IMAGE_DEF;

/// The peripherals of the tasks, and the indices of those that a restart of each task resets
/// (SPH-SUP-011).
#[derive(Clone, Copy, Debug)]
pub struct Restarts {
    /// The peripherals that the manifest gives to the tasks.
    pub peripherals: &'static [TaskPeripheral],
    /// For each task, the indices into `peripherals` that its restart resets.
    pub resets: &'static [&'static [u8]],
}

/// The chip layer of the RP2350 on core 0. `P` gives the processor operations of the architecture
/// of core 0 (SPH-SHIM-047).
pub struct Rp2350<P: Processor> {
    restarts: Restarts,
    crystal_hz: u32,
    controlled: &'static [ControlledPin],
    stops: &'static [Stop],
    cores: OtherCores,
    processor: PhantomData<P>,
}

/// The other cores that core 0 starts: the kernel image of each, and whether core 1 runs RISC-V
/// (SPH-CHIP-RP2350-014, SPH-CHIP-RP2350-020).
#[derive(Clone, Copy, Debug)]
pub struct OtherCores {
    /// The base of the kernel image of each other core that runs a task, in core order.
    pub images: &'static [(u8, u32)],
    /// True when core 1 runs the RISC-V architecture.
    pub core1_riscv: bool,
}

impl<P: Processor> Rp2350<P> {
    /// Disarms the alarm and enables its interrupt in TIMER0. The shim core asks the architecture
    /// layer to enable the interrupt in the interrupt controller (SPH-SHIM-046). `cores` holds the
    /// vector table of the kernel of each other core that runs a task; core 0 starts each of them
    /// when it prepares the peripherals (SPH-CHIP-RP2350-014, SPH-CHIP-RP2350-020).
    pub fn start(
        restarts: Restarts,
        crystal_hz: u32,
        controlled: &'static [ControlledPin],
        stops: &'static [Stop],
        cores: OtherCores,
    ) -> Rp2350<P> {
        start_alarm(TIMER0);
        Rp2350 {
            restarts,
            crystal_hz,
            controlled,
            stops,
            cores,
            processor: PhantomData,
        }
    }
}

/// Reads the bits of DOORBELL_IN through its clear register, and clears the bits that it read. A bit
/// that a sender sets after the read stays set and fires the line again.
fn take_doorbell(clear: Register<u32>) -> u32 {
    let bits = clear.read() & DOORBELL_BITS;
    clear.write(bits);
    bits
}

/// DOORBELL_IN_CLR of the bank of the SIO that core 1 reaches under FORCE_CORE_NS.
const CORE1_DOORBELL_IN_CLR: Register<u32> = reg::<SIO, 0x18c>();

/// The safe state of core 1: its alarm disarmed, the safe-state word of its kernel written, and
/// core 1 stopped. Core 1 owns no output, so nothing else changes. The caller disables interrupts
/// (SPH-CHIP-RP2350-017).
pub fn enter_core1_safe_state() -> ! {
    stop_alarm(TIMER1);
    SOPHRON_SAFE_STATE.store(SAFE_STATE_ENTERED, Ordering::SeqCst);
    // HA-ALLOW(HA-BOUNDED-LOOP): the safe state does not end; core 0 or a reset of the chip ends it.
    loop {
        core::hint::spin_loop();
    }
}

/// The steps of the safe state of core 1: it drives no controlled pin (SPH-MC-003), so it only sets
/// the secret regions to zero (SPH-PORT-100).
pub struct Core1SecretClear;

impl SafeStateSteps for Core1SecretClear {
    fn outputs_inactive(&mut self) {}

    fn zero_byte(&mut self, address: u32) {
        zero_secret_byte(address);
    }
}

/// The chip layer of the RP2350 on core 1, in the domain that core 0 set: TIMER1 is its time base,
/// and it reaches no peripheral other than its doorbell (SPH-CHIP-RP2350-013, SPH-CHIP-RP2350-016).
pub struct Rp2350Core1 {
    _private: (),
}

impl Rp2350Core1 {
    /// Disarms the alarm of TIMER1 and enables its interrupt. Core 0 started the tick of TIMER1 and
    /// copied the count of TIMER0 into it before it started core 1 (SPH-CHIP-RP2350-016).
    pub fn start() -> Rp2350Core1 {
        start_alarm(TIMER1);
        Rp2350Core1 { _private: () }
    }
}

impl Chip for Rp2350Core1 {
    const SELF_TEST_STEPS: &'static [SelfTestStep] = &SELF_TEST_STEPS;
    const SAFETY_MECHANISMS: &'static [Mechanism] = &SAFETY_MECHANISMS;
    const TASK_PERIPHERAL_AREAS: &'static [Area] = &crate::peripherals::TASK_PERIPHERAL_AREAS;
    const SAFETY_TASK_AREAS: &'static [Area] = &crate::peripherals::SAFETY_TASK_AREAS;
    const READ_ONLY_AREAS: &'static [Area] = &crate::peripherals::READ_ONLY_AREAS;

    fn alarm_irq(&self) -> u8 {
        CORE1_ALARM_IRQ
    }

    /// Core 0 prepared each peripheral and set the domain of core 1; core 1 reaches no register that
    /// prepares a peripheral (SPH-CHIP-RP2350-013).
    fn prepare_peripherals(&mut self, _regions: &[RegionEntry]) {}

    /// The chip layer of core 1 (SPH-MC-006).
    fn core(&self) -> u8 {
        1
    }

    fn now_us(&mut self) -> u64 {
        timer_now(TIMER1)
    }

    /// The domain of core 1 does not include OTP, so core 1 gives none (SPH-CHIP-RP2350-025).
    fn device_id(&mut self) -> Option<DeviceId> {
        CORE1_DEVICE_ID
    }

    fn set_alarm(&mut self, at_us: Option<u64>) {
        set_timer_alarm(TIMER1, at_us);
    }

    /// Sets each byte of each secret region of the table part of core 1 to zero, then stops core 1
    /// (SPH-PORT-100). Core 1 drives no controlled pin (SPH-MC-003).
    fn enter_safe_state(&mut self, secrets: &[RegionEntry]) {
        apply_safe_state(&mut Core1SecretClear, secrets);
        enter_core1_safe_state()
    }

    /// Clears the doorbell bits of core 1 before the owner of the doorbell interrupt wakes
    /// (SPH-CHIP-RP2350-015).
    fn acknowledge(&mut self, irq: u8) {
        if irq == DOORBELL_IRQ {
            CORE1_DOORBELL_IN_CLR.write(DOORBELL_BITS);
        }
    }

    /// Reads and clears the doorbell bits of core 1: each bit is a source of line 28
    /// (SPH-CHIP-RP2350-015).
    fn pending_sources(&mut self, line: u8) -> Option<u32> {
        if line != DOORBELL_IRQ {
            return None;
        }
        Some(take_doorbell(CORE1_DOORBELL_IN_CLR))
    }

    fn source_of(&self, irq: u8) -> Option<(u8, u8)> {
        doorbell_source(irq)
    }

    /// The only peripheral of a task of core 1 is its doorbell, which has no reset.
    fn reset_peripherals(&mut self, _task: TaskIndex) {}
}

impl<P: Processor> Chip for Rp2350<P> {
    const SELF_TEST_STEPS: &'static [SelfTestStep] = &SELF_TEST_STEPS;
    const SAFETY_MECHANISMS: &'static [Mechanism] = &SAFETY_MECHANISMS;
    const TASK_PERIPHERAL_AREAS: &'static [Area] = &crate::peripherals::TASK_PERIPHERAL_AREAS;
    const SAFETY_TASK_AREAS: &'static [Area] = &crate::peripherals::SAFETY_TASK_AREAS;
    const READ_ONLY_AREAS: &'static [Area] = &crate::peripherals::READ_ONLY_AREAS;

    fn alarm_irq(&self) -> u8 {
        ALARM_IRQ
    }

    /// Starts the clocks of the USB controller when a task owns it, then prepares each peripheral
    /// and opens it. In a system of two cores, it then sets the domain of core 1 and starts it. A PLL
    /// that does not lock, or a core that does not start in its domain, gives the safe state before
    /// the first task starts (SPH-CHIP-RP2350-011, SPH-CHIP-RP2350-013, SPH-CHIP-RP2350-014).
    fn prepare_peripherals(&mut self, regions: &[RegionEntry]) {
        let mut usb = false;
        for peripheral in self.restarts.peripherals {
            usb |= peripheral.usb;
        }
        if usb && !start_usb_clocks(self.crystal_hz) {
            enter_safe_state(self.controlled, self.stops, &[]);
        }
        for peripheral in self.restarts.peripherals {
            prepare_peripheral(peripheral);
        }
        if self.cores.images.is_empty() {
            open_peripherals(regions);
            return;
        }
        if !start_other_cores(self, regions) {
            enter_safe_state(self.controlled, self.stops, &[]);
        }
    }

    /// The chip layer of core 0, the safety core (SPH-CHIP-RP2350-001).
    fn core(&self) -> u8 {
        0
    }

    fn now_us(&mut self) -> u64 {
        timer_now(TIMER0)
    }

    /// Reads the rows CHIPID0 to CHIPID3 through the guarded ECC alias of OTP: a read that fails
    /// gives a bus fault, which commands the safe state (SPH-CHIP-RP2350-024).
    fn device_id(&mut self) -> Option<DeviceId> {
        let [low, high] = CHIPID_WORDS;
        device_id_of([low.read(), high.read()])
    }

    fn set_alarm(&mut self, at_us: Option<u64>) {
        set_timer_alarm(TIMER0, at_us);
    }

    fn enter_safe_state(&mut self, secrets: &[RegionEntry]) {
        enter_safe_state(self.controlled, self.stops, secrets)
    }

    /// Each interrupt of a task is its own line of the interrupt controller of the processor. The
    /// doorbell holds its interrupt until its bits clear, so the chip layer clears them before the
    /// owner wakes (SPH-CHIP-RP2350-015).
    fn acknowledge(&mut self, irq: u8) {
        if irq == DOORBELL_IRQ {
            NS_MIRROR_DOORBELL_IN_CLR.write(DOORBELL_BITS);
        }
    }

    /// Reads and clears the Non-secure doorbell bits of core 0, which core 1 rings: each bit is a
    /// source of line 28 (SPH-CHIP-RP2350-015).
    fn pending_sources(&mut self, line: u8) -> Option<u32> {
        if line != DOORBELL_IRQ {
            return None;
        }
        Some(take_doorbell(NS_MIRROR_DOORBELL_IN_CLR))
    }

    fn source_of(&self, irq: u8) -> Option<(u8, u8)> {
        doorbell_source(irq)
    }

    /// Resets each peripheral of the task by its RESETS bits, and sets its pins again
    /// (SPH-CHIP-RP2350-007). A window of control registers has no reset.
    fn reset_peripherals(&mut self, task: TaskIndex) {
        let Some(indices) = self.restarts.resets.get(task.as_usize()) else {
            return;
        };
        for index in indices.iter() {
            let Some(peripheral) = self.restarts.peripherals.get(usize::from(*index)) else {
                continue;
            };
            let counted = [true];
            let bits = reset_mask(core::slice::from_ref(peripheral), &counted);
            if bits == 0 {
                continue;
            }
            RESETS_RESET_SET.write(bits);
            prepare_peripheral(peripheral);
        }
    }
}
