// @relation(DEMO-S32K3-001, BOARD-FRDM-S32K3-001, BOARD-FRDM-S32K3-002, BOARD-FRDM-S32K3-003, BOARD-FRDM-S32K3-009, SPH-CHIP-S32K3-002, SPH-CHIP-S32K3-003, SPH-BLD-042, SPH-STK-054, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The kernel image of the S32K3 demonstration system for board `frdm-a-s32k358`: the kernel core,
//! the shim core, the ARMv7-M architecture layer, the S32K3 chip layer and the image table
//! (DEMO-S32K3-001). It holds no task code.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![allow(missing_docs, reason = "Baseline profile kernel image")]

#[cfg(target_os = "none")]
use hs_sophron_chip_s32k3 as chip;

/// The image; it exists for the target only.
#[cfg(target_os = "none")]
mod image {
    #[allow(dead_code, reason = "generated declarations for the whole manifest")]
    mod generated {
        include!(concat!(env!("OUT_DIR"), "/sophron_generated.rs"));
    }

    use super::chip;
    use chip::{ALARM_IRQ, Buffer, S32k3, enter_safe_state, reset, start_up};
    use hs_sophron_shim_core::AfterRamTest;

    // The peripherals of the tasks, and the controlled pins, the oscillator and the DMA buffers of the
    // board: the build stops when the chip layer does not support one (SPH-PORT-026, SPH-BLD-031,
    // SPH-BLD-041).
    include!(concat!(env!("OUT_DIR"), "/task_peripherals.rs"));
    include!(concat!(env!("OUT_DIR"), "/board_frdm-a-s32k358.rs"));

    use core::cell::UnsafeCell;
    use hs_sophron_arch_armv7m::{
        ArmV7m, ArmV7mProcessor, configure, disable_interrupts, start, take, trap_of,
    };
    use hs_sophron_shim_core::{CoreState, ShimCore};

    /// The crystal of the board declaration (BOARD-FRDM-S32K3-002, SPH-PORT-075). The chip layer
    /// starts a crystal, so the build stops when the board declares none.
    #[allow(clippy::panic, reason = "a panic in a constant stops the build")]
    const CRYSTAL_HZ: u32 = if let Some(oscillator) = SOPHRON_OSCILLATOR {
        oscillator.frequency_hz
    } else {
        panic!("the board declares no crystal, and the S32K3 chip layer needs one")
    };

    /// The pads of EOUT0 and EOUT1 from the fault pins of the board declaration (BOARD-FRDM-S32K3-009,
    /// SPH-CHIP-S32K3-050, SPH-BLD-063). The build stops when the board names no pad of FCCU_ERR0 or
    /// of FCCU_ERR1 for them.
    #[allow(clippy::panic, reason = "a panic in a constant stops the build")]
    const EOUT_PADS: chip::EoutPads = if let Some(pads) = chip::eout_pads(SOPHRON_FAULT_PINS) {
        pads
    } else {
        panic!(
            "board `frdm-a-s32k358` names no pad of FCCU_ERR0 for EOUT0 or of FCCU_ERR1 for EOUT1, and the S32K3 chip layer needs both"
        )
    };

    /// The number of DMA buffers in the list of DMA buffers of the kernel image (SPH-BLD-042). The
    /// build stops at a list that is not well formed.
    #[allow(clippy::panic, reason = "a panic in a constant stops the build")]
    const DMA_BUFFERS: usize = if let Some(count) = chip::dma_buffer_count(&SOPHRON_DMA_BUFFERS) {
        count
    } else {
        panic!("the list of DMA buffers of the kernel image is not well formed")
    };

    /// The DMA buffers of the system, each with the XRDC domain of its bus master, from the bytes of
    /// the section `.sophron.dma` (SPH-CHIP-S32K3-011, SPH-BLD-042). The
    /// build stops at a bus master that the chip layer does not know.
    #[allow(clippy::panic, reason = "a panic in a constant stops the build")]
    static BUFFERS: [Buffer; DMA_BUFFERS] = match chip::dma_buffers(&SOPHRON_DMA_BUFFERS) {
        Ok(buffers) => buffers,
        Err(chip::ListError::UnknownMaster) => {
            panic!("the S32K3 chip layer gives no XRDC domain to a bus master of the board")
        }
        Err(chip::ListError::Malformed) => {
            panic!("the list of DMA buffers of the kernel image is not well formed")
        }
    };

    type Shim = ShimCore<'static, 'static, ArmV7m, S32k3<ArmV7mProcessor>>;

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

    // SAFETY: the kernel linker script defines the symbol at the vector table of the kernel image
    // (SPH-BLD-040); the image header takes its address and never reads through it.
    unsafe extern "C" {
        /// The vector table of the kernel image, which the linker script places after the image
        /// metadata record (SPH-BLD-040).
        safe static __sophron_vectors: u32;
    }

    /// The image header of the chip layer in the section that the kernel linker script places at the
    /// base of the program flash (SPH-CHIP-S32K3-002, SPH-BLD-040). The kernel image holds it, not
    /// the chip layer crate, because a task image that takes a constant of the chip layer has no
    /// vector table.
    // SAFETY: only this item of the kernel image is in the section `.sophron.boot_block`.
    #[unsafe(link_section = ".sophron.boot_block")]
    #[used]
    static IMAGE_HEADER: chip::ImageHeader<&u32> = chip::image_header(&__sophron_vectors);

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

    /// Copies the kernel data and zeroes the kernel zero-initialised data. The kernel data is in the
    /// DTCM, which takes 32-bit writes, and no code reads it before this loop writes it
    /// (SPH-CHIP-S32K3-003).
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
        // The chip has no shared interrupt controller, and no task owns a port register, so a restart
        // puts back no pin (SPH-BLD-026).
        let _: &[chip::InterruptLine] = SOPHRON_INTERRUPT_LINES;
        let _: &[u64] = &SOPHRON_HELD_PINS;
        let _: &[&[u8]] = &SOPHRON_RESTART_RESETS;
        let _: &[chip::Stop] = SOPHRON_SAFE_STATE_STOPS;
        reset::<ArmV7mProcessor>(SOPHRON_CONTROLLED_PINS, CRYSTAL_HZ);
        // The RAM test runs before the kernel data exists, and initialises the ECC of the SRAM
        // (SPH-PORT-085, SPH-CHIP-S32K3-003).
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
                S32k3::start(
                    SOPHRON_TASK_PERIPHERALS,
                    &generated::SOPHRON_TABLE,
                    &BUFFERS,
                    chip::Board {
                        controlled: SOPHRON_CONTROLLED_PINS,
                        crystal_hz: CRYSTAL_HZ,
                        eout: EOUT_PADS,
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
        enter_safe_state(SOPHRON_CONTROLLED_PINS, secrets.as_slice())
    }

    #[panic_handler]
    fn on_panic(_info: &core::panic::PanicInfo<'_>) -> ! {
        sophron_halt()
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
