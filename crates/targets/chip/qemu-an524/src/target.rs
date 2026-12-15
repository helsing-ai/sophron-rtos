// @relation(SPH-CHIP-AN524-001, SPH-CHIP-AN524-002, SPH-CHIP-AN524-003, SPH-CHIP-AN524-004, SPH-PORT-096, SPH-PORT-098, SPH-PORT-091, SPH-PORT-100, SPH-PORT-085, SPH-PORT-099, SPH-STK-054, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The register access and the semihosting calls of the chip layer for the QEMU machine mps3-an524. Each
//! address is the Secure alias of its device, because the system runs in Secure state, and each
//! register is a constant that the compiler checks (SPH-PORT-096).

use crate::DEVICE_ID;
use crate::clock::{ALARM_IRQ, Clock, alarm_ticks};
use crate::identity::{SCC_BASE, SCC_ID_OFFSET, is_an524};
use crate::mechanisms::SAFETY_MECHANISMS;
use crate::ppc::ppc_access;
use crate::ram::TESTED_RAM;
use crate::selftest::SELF_TEST_STEPS;
use core::marker::PhantomData;
use core::ops::Range;
use hs_sophron_register::{Register, RegisterAreas};
use hs_sophron_shim_core::{
    AfterRamTest, Area, Chip, Mechanism, Processor, Ram, RamAccess, RamFault, RamPass, RamPlan,
    SafeStateSteps, SelfTestStep, apply_safe_state, start_up_ram_test, test_rams,
};
use hs_sophron_table::RegionEntry;
use hs_sophron_task::DeviceId;

/// The register areas of mps3-an524.
struct Areas;

// SAFETY: each area is a device of the machine, in its Secure alias, and holds no Rust allocation
// (Arm AN524, memory map; QEMU `hw/arm/mps2-tz.c`): the dual timer and the Secure privilege control
// block of the SSE-200 subsystem, and the SCC of the FPGA image.
#[allow(unsafe_code)]
unsafe impl RegisterAreas for Areas {
    const AREAS: &'static [Range<usize>] = &[
        0x5000_2000..0x5000_3000,
        0x5008_0000..0x5008_1000,
        0x5130_0000..0x5130_1000,
    ];
}

/// The SCC ID register of the FPGA image (SPH-PORT-099).
const SCC_ID: Register<u32> = Register::new::<Areas, SCC_BASE, SCC_ID_OFFSET>();

/// The base address of the SSE-200 dual timer, Secure alias.
const DUALTIMER: usize = 0x5000_2000;
/// The Secure privilege control block of the SSE-200 subsystem.
const SPCB: usize = 0x5008_0000;
/// The Secure unprivileged access register of the expansion APB controller 2.
const APBSPPPCEXP2: Register<u32> = Register::new::<Areas, SPCB, 0xC8>();

/// Gives the word register at `OFFSET` of the dual timer (SPH-PORT-096).
const fn timer<const OFFSET: usize>() -> Register<u32> {
    Register::new::<Areas, DUALTIMER, OFFSET>()
}

/// Counter 1: load, value and control. Counter 2 is at offset 0x20.
const TIMER1_LOAD: Register<u32> = timer::<0x00>();
const TIMER1_VALUE: Register<u32> = timer::<0x04>();
const TIMER1_CONTROL: Register<u32> = timer::<0x08>();
const TIMER2_LOAD: Register<u32> = timer::<0x20>();
const TIMER2_CONTROL: Register<u32> = timer::<0x28>();
const TIMER2_INTCLR: Register<u32> = timer::<0x2C>();
/// CONTROL: enabled, 32-bit, free-running, no interrupt.
const CONTROL_FREE_RUNNING: u32 = (1 << 7) | (1 << 1);
/// CONTROL: enabled, periodic mode so that LOAD sets the count, interrupt, 32-bit, one-shot.
const CONTROL_ONE_SHOT: u32 = (1 << 7) | (1 << 6) | (1 << 5) | (1 << 1) | 1;

/// Semihosting operation SYS_WRITE0: write a zero-terminated string to the console.
const SYS_WRITE0: u32 = 0x04;
/// Semihosting operation SYS_EXIT.
const SYS_EXIT: u32 = 0x18;
/// SYS_EXIT reason ADP_Stopped_ApplicationExit: the emulator exits with status 0. Each other
/// reason gives status 1.
const APPLICATION_EXIT: u32 = 0x2_0026;
/// SYS_EXIT reason ADP_Stopped_RunTimeErrorUnknown: the emulator exits with status 1.
const RUN_TIME_ERROR: u32 = 0x2_0023;

/// Writes a zero-terminated byte string to the console of the emulator.
pub fn write<P: Processor>(text: &core::ffi::CStr) {
    let address = u32::try_from(text.as_ptr().addr()).unwrap_or(0);
    let _ = P::semihost(SYS_WRITE0, address);
}

/// Stops the emulator with exit status 0 when `success` is true, and 1 otherwise.
pub fn exit<P: Processor>(success: bool) -> ! {
    let reason = if success {
        APPLICATION_EXIT
    } else {
        RUN_TIME_ERROR
    };
    let _ = P::semihost(SYS_EXIT, reason);
    // HA-ALLOW(HA-BOUNDED-LOOP): SYS_EXIT does not return; the loop only satisfies the type.
    loop {
        core::hint::spin_loop();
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

/// The steps of the safe state of the emulated target: it has no controlled pin.
struct EmulatedSafeState;

impl SafeStateSteps for EmulatedSafeState {
    fn outputs_inactive(&mut self) {}

    fn zero_byte(&mut self, address: u32) {
        zero_secret_byte(address);
    }
}

/// The safe state of the emulated target: each byte of each region of `secrets` zero, then report
/// and stop (SPH-PORT-100). The caller disables interrupts first.
pub fn halt_with_secrets<P: Processor>(secrets: &[RegionEntry]) -> ! {
    apply_safe_state(&mut EmulatedSafeState, secrets);
    halt::<P>()
}

/// The safe state of the emulated target, with no state: report and stop (SPH-CHIP-AN524-002). The
/// caller disables interrupts first.
pub fn halt<P: Processor>() -> ! {
    write::<P>(c"sophron: safe state\n");
    exit::<P>(false)
}

/// The start-up tests of the chip layer, as the first code of the reset handler after the memory
/// preparation (SPH-STK-054). The identity of the machine is checked first (SPH-PORT-099), so that
/// an image for another machine writes no RAM. Then each word of the tested RAM gets March C-
/// (SPH-PORT-085), with the stack of the reset handler at `stack_top`. `K` continues the reset, or
/// commands the safe state on a failure. The emulator gives no RAM fault, so a host test of the
/// routine shows the failure path.
pub fn start_up<P: Processor, K: AfterRamTest>(stack_top: u32) -> ! {
    if !is_an524(P::identity(), SCC_ID.read()) {
        K::failed()
    }
    start_up_ram_test::<P, An524Ram, K>(stack_top)
}

/// The RAM of the start-up test: 32-bit words of the SRAM.
struct An524Ram;

impl RamPlan for An524Ram {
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
        // SAFETY: the start-up test gives an aligned word of the tested RAM, which the board maps.
        // No Rust value lives in the word: the kernel data is not yet copied, and the stack of the
        // test is outside the part that the pass tests.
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

/// Permits unprivileged access to the peripherals of the device regions of the image table, and to
/// no other peripheral (SPH-CHIP-AN524-003).
pub fn open_peripherals(regions: &[RegionEntry]) {
    APBSPPPCEXP2.write(ppc_access(regions).apb_exp2);
}

/// The chip layer of the QEMU machine mps3-an524. The emulator serves the semihosting calls of the safe state through
/// the processor operations `P` of the architecture layer (SPH-PORT-065).
pub struct QemuAn524<P: Processor> {
    clock: Clock,
    processor: PhantomData<P>,
}

impl<P: Processor> QemuAn524<P> {
    /// Starts the free-running counter and stops the alarm counter. The shim core asks the
    /// architecture layer to enable the alarm interrupt at the priority of each trap (SPH-SHIM-046),
    /// and the image table holds no record of it, so the shim core never masks it.
    pub fn start() -> QemuAn524<P> {
        TIMER2_CONTROL.write(0);
        TIMER2_INTCLR.write(1);
        TIMER1_CONTROL.write(0);
        TIMER1_LOAD.write(u32::MAX);
        TIMER1_CONTROL.write(CONTROL_FREE_RUNNING);
        QemuAn524 {
            clock: Clock::START,
            processor: PhantomData,
        }
    }
}

impl<P: Processor> Chip for QemuAn524<P> {
    const SELF_TEST_STEPS: &'static [SelfTestStep] = &SELF_TEST_STEPS;
    const SAFETY_MECHANISMS: &'static [Mechanism] = &SAFETY_MECHANISMS;
    const TASK_PERIPHERAL_AREAS: &'static [Area] = &crate::peripherals::TASK_PERIPHERAL_AREAS;
    const SAFETY_TASK_AREAS: &'static [Area] = &crate::peripherals::SAFETY_TASK_AREAS;
    const READ_ONLY_AREAS: &'static [Area] = &crate::peripherals::READ_ONLY_AREAS;

    fn alarm_irq(&self) -> u8 {
        ALARM_IRQ
    }

    /// The emulator gives each peripheral a clock and no pins, so the preparation is the access of
    /// the peripheral protection controllers (SPH-CHIP-AN524-003, SPH-PORT-063).
    fn prepare_peripherals(&mut self, regions: &[RegionEntry]) {
        open_peripherals(regions);
    }

    /// The emulated machine runs the system on one core.
    fn core(&self) -> u8 {
        0
    }

    fn now_us(&mut self) -> u64 {
        self.clock.update(TIMER1_VALUE.read())
    }

    /// The emulated machine holds no unique ID (SPH-CHIP-AN524-004).
    fn device_id(&mut self) -> Option<DeviceId> {
        DEVICE_ID
    }

    fn set_alarm(&mut self, at_us: Option<u64>) {
        TIMER2_CONTROL.write(0);
        TIMER2_INTCLR.write(1);
        let Some(at_us) = at_us else {
            return;
        };
        let now = self.now_us();
        TIMER2_CONTROL.write(CONTROL_ONE_SHOT);
        TIMER2_LOAD.write(alarm_ticks(now, at_us));
    }

    fn enter_safe_state(&mut self, secrets: &[RegionEntry]) {
        halt_with_secrets::<P>(secrets)
    }

    /// The emulated machine has no shared interrupt controller: each interrupt of a task is its own
    /// line of the interrupt controller of the processor (SPH-SHIM-027).
    fn acknowledge(&mut self, _irq: u8) {}

    /// The emulated UART keeps no state that a restarted task must not see, and the emulator has no
    /// per-peripheral reset (SPH-SUP-011).
    fn reset_peripherals(&mut self, _task: hs_sophron_task::TaskIndex) {}
}
