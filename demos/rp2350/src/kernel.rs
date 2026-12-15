// @relation(DEMO-RP2350-001, BOARD-PIZERO-001, BOARD-PIZERO-003, BOARD-PIZERO-004, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The kernel image of the demonstration system for board `rp2350-pizero`: the kernel core, the
//! shim core, the ARMv8-M architecture layer in Secure state, the image table and the chip layer of
//! the RP2350 (SPH-PORT-024, DEMO-RP2350-001).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![allow(missing_docs, reason = "Baseline profile kernel image")]

#[cfg(target_os = "none")]
use hs_sophron_chip_rp2350 as chip;

/// The image; it exists for the target only.
#[cfg(target_os = "none")]
mod image {
    #[allow(dead_code, reason = "generated declarations for the whole manifest")]
    mod generated {
        include!(concat!(env!("OUT_DIR"), "/sophron_generated.rs"));
    }

    use super::chip;
    use chip::{ALARM_IRQ, Restarts, Rp2350, enter_safe_state, reset, start_up};
    use hs_sophron_shim_core::AfterRamTest;

    // The peripherals of the tasks, and the controlled pins and safe-state stops of the board: the
    // build stops when the chip layer does not support one (SPH-PORT-026, SPH-BLD-031).
    include!(concat!(env!("OUT_DIR"), "/task_peripherals.rs"));
    include!(concat!(env!("OUT_DIR"), "/board_rp2350-pizero.rs"));

    use core::cell::UnsafeCell;
    use hs_sophron_arch_armv8m::{
        ArmV8m, ArmV8mProcessor, configure, disable_interrupts, start, take, trap_of,
    };
    use hs_sophron_shim_core::{CoreState, ShimCore};

    /// The crystal of the board declaration (BOARD-PIZERO-003, SPH-PORT-075). The chip layer starts a
    /// crystal, so the build stops when the board declares none.
    #[allow(clippy::panic, reason = "a panic in a constant stops the build")]
    const CRYSTAL_HZ: u32 = if let Some(oscillator) = SOPHRON_OSCILLATOR {
        oscillator.frequency_hz
    } else {
        panic!("the board declares no crystal, and the RP2350 chip layer needs one")
    };

    type Shim = ShimCore<'static, 'static, ArmV8m, Rp2350<ArmV8mProcessor>>;

    /// The shim core. Only the trap path reaches it, and traps do not nest (SPH-SHIM-040).
    struct ShimCell(UnsafeCell<Option<Shim>>);
    // SAFETY: as above; the trap exceptions share one priority.
    unsafe impl Sync for ShimCell {}
    static SHIM: ShimCell = ShimCell(UnsafeCell::new(None));

    /// The state of the shim core, which the boot fills in place (SPH-SHIM-082). Only the boot
    /// takes it, once, and the shim core in `SHIM` then holds the only reference to it.
    struct StateCell(UnsafeCell<CoreState<'static>>);
    // SAFETY: as above; only the first trap takes it.
    unsafe impl Sync for StateCell {}
    static STATE: StateCell = StateCell(UnsafeCell::new(CoreState::INITIAL));

    unsafe extern "C" {
        safe static __sophron_kernel_data_start: u32;
        safe static __sophron_kernel_data_end: u32;
        safe static __sophron_kernel_data_load: u32;
        safe static __sophron_kernel_bss_start: u32;
        safe static __sophron_kernel_bss_end: u32;
        safe static __sophron_idle_stack_top: u32;
        safe static __sophron_main_stack_top: u32;
    }

    fn address_of(symbol: &u32) -> u32 {
        u32::try_from((&raw const *symbol).addr()).unwrap_or(0)
    }

    /// Copies the kernel data and zeroes the kernel zero-initialised data.
    fn initialise_kernel_memory() {
        let mut target = (&raw const __sophron_kernel_data_start).cast_mut();
        let mut source = &raw const __sophron_kernel_data_load;
        let end = &raw const __sophron_kernel_data_end;
        // SAFETY: the linker script gives word-aligned bounds in kernel RAM and flash; nothing reads
        // the sections before this loop ends.
        unsafe {
            while target.cast_const() < end {
                target.write_volatile(source.read_volatile());
                target = target.add(1);
                source = source.add(1);
            }
            let mut target = (&raw const __sophron_kernel_bss_start).cast_mut();
            let end = &raw const __sophron_kernel_bss_end;
            while target.cast_const() < end {
                target.write_volatile(0);
                target = target.add(1);
            }
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn sophron_reset() -> ! {
        // The chip has no shared interrupt controller, and a window of control registers has no
        // reset, so a restart puts back no pin that a task holds (SPH-CHIP-RP2350-007).
        let _: &[chip::InterruptLine] = SOPHRON_INTERRUPT_LINES;
        let _: &[u64] = &SOPHRON_HELD_PINS;
        reset(SOPHRON_CONTROLLED_PINS, CRYSTAL_HZ);
        // The identity check and the RAM test run before the kernel data exists (SPH-PORT-099,
        // SPH-PORT-085).
        start_up::<ArmV8mProcessor, Reset>(address_of(&__sophron_main_stack_top))
    }

    /// The rest of the reset after the start-up tests of the chip layer.
    struct Reset;

    impl AfterRamTest for Reset {
        fn tested() -> ! {
            initialise_kernel_memory();
            configure();
            start(
                address_of(&__sophron_idle_stack_top),
                address_of(&__sophron_main_stack_top),
            )
        }

        fn failed() -> ! {
            sophron_halt()
        }
    }

    /// One trap. The first trap is the supervisor call of the idle context, which boots the shim core.
    #[unsafe(no_mangle)]
    pub extern "C" fn sophron_trap(exception: u32) {
        // SAFETY: the trap path is the only user of the shim core, and traps do not nest.
        let shim = unsafe { &mut *SHIM.0.get() };
        let Some(shim) = shim else {
            let Some(arch) = take() else { sophron_halt() };
            // SAFETY: the first trap is the only one that reaches this branch, so no other reference
            // to the state exists.
            let state = unsafe { &mut *STATE.0.get() };
            *shim = Some(ShimCore::boot(
                state,
                &generated::SOPHRON_TABLE,
                &SOPHRON_BOOT_AREAS,
                arch,
                Rp2350::start(
                    Restarts {
                        peripherals: SOPHRON_TASK_PERIPHERALS,
                        resets: &SOPHRON_RESTART_RESETS,
                    },
                    CRYSTAL_HZ,
                    SOPHRON_CONTROLLED_PINS,
                    SOPHRON_SAFE_STATE_STOPS,
                    chip::OtherCores {
                        images: SOPHRON_CORE_VECTORS,
                        core1_riscv: SOPHRON_CORE1_RISCV,
                    },
                ),
            ));
            return;
        };
        shim.trap(trap_of(exception, ALARM_IRQ));
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn sophron_halt() -> ! {
        disable_interrupts();
        // The secret regions of the image table are zero in the safe state of a panic or a fault of
        // privileged code too (SPH-PORT-100).
        let secrets = hs_sophron_shim_core::secret_regions_of(&generated::SOPHRON_TABLE);
        enter_safe_state(
            SOPHRON_CONTROLLED_PINS,
            SOPHRON_SAFE_STATE_STOPS,
            secrets.as_slice(),
        )
    }

    #[panic_handler]
    fn on_panic(_info: &core::panic::PanicInfo<'_>) -> ! {
        sophron_halt()
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
