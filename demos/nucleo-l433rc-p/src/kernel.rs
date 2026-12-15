// @relation(DEMO-NUCLEO-L4-001, BOARD-NUCLEO-L4-001, BOARD-NUCLEO-L4-002, BOARD-NUCLEO-L4-004, BOARD-NUCLEO-L4-006, BOARD-NUCLEO-L4-007, SPH-CHIP-L4-001, SPH-CHIP-L4-036, SPH-BLD-041, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The kernel image of the demonstration system for board `nucleo-l433rc-p`: the kernel core, the
//! shim core, the ARMv7-M architecture layer, the image table and the STM32L4 chip layer
//! (SPH-PORT-024, DEMO-NUCLEO-L4-001). It holds no task code.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![allow(missing_docs, reason = "Baseline profile kernel image")]

/// The image; it exists for the target only.
#[cfg(target_os = "none")]
mod image {
    #[allow(dead_code, reason = "generated declarations for the whole manifest")]
    mod generated {
        include!(concat!(env!("OUT_DIR"), "/sophron_generated.rs"));
    }

    use core::cell::UnsafeCell;
    use hs_sophron_arch_armv7m::{
        ArmV7m, ArmV7mProcessor, configure, disable_interrupts, start, take, trap_of,
    };
    use hs_sophron_chip_stm32l4 as chip;
    use hs_sophron_chip_stm32l4::{ALARM_IRQ, Stm32l4, enter_safe_state, reset, start_up};
    use hs_sophron_shim_core::{AfterRamTest, CoreState, ShimCore};

    // The peripherals of the tasks with the pins of the board, and the controlled pins and the
    // oscillator of the board: the build stops when the chip layer does not support one
    // (SPH-PORT-026, SPH-BLD-031, SPH-BLD-037, SPH-BLD-041).
    include!(concat!(env!("OUT_DIR"), "/task_peripherals.rs"));
    include!(concat!(env!("OUT_DIR"), "/board_nucleo-l433rc-p.rs"));

    /// The chip of the board: the STM32L433, which the chip variant of the STM32L431 serves
    /// (SPH-CHIP-L4-001).
    const VARIANT: chip::Variant = chip::Variant::Stm32l431;
    /// The PLL source of the board: the HSI16, because the board states no oscillator
    /// (BOARD-NUCLEO-L4-002, SPH-CHIP-L4-036).
    const SOURCE: chip::PllSource = chip::pll_source(SOPHRON_OSCILLATOR);

    type Shim = ShimCore<'static, 'static, ArmV7m, Stm32l4<ArmV7mProcessor>>;

    /// The shim core. Only the trap path reaches it, and traps do not nest (SPH-ARCH-V7M-010).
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
        reset::<ArmV7mProcessor>(VARIANT, SOURCE, SOPHRON_CONTROLLED_PINS);
        // The RAM test runs before the kernel data exists (SPH-PORT-085).
        start_up::<ArmV7mProcessor, Reset>(address_of(&__sophron_main_stack_top))
    }

    /// The rest of the reset after the start-up test of the chip layer.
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
                Stm32l4::start(
                    VARIANT,
                    chip::Restarts {
                        peripherals: SOPHRON_TASK_PERIPHERALS,
                        resets: &SOPHRON_RESTART_RESETS,
                        held: &SOPHRON_HELD_PINS,
                    },
                    chip::SafeOutputs {
                        controlled: SOPHRON_CONTROLLED_PINS,
                        stops: SOPHRON_SAFE_STATE_STOPS,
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

    // The interrupt lines of the system: the chip layer serves none, so the list is empty.
    const _: &[chip::InterruptLine] = SOPHRON_INTERRUPT_LINES;
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
