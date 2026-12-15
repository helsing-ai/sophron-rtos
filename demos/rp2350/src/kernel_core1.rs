// @relation(DEMO-RP2350-007, SPH-MC-002, SPH-MC-005, SPH-CHIP-RP2350-017, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The kernel image of core 1 of board `rp2350-pizero`: the kernel core, the shim core, the ARMv8-M or
//! the RV32 architecture layer and the chip layer of core 1 of the RP2350, with the image table part of core 1
//! (SPH-MC-002, DEMO-RP2350-007). Core 0 starts it in the domain of core 1.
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
        include!(concat!(env!("OUT_DIR"), "/sophron_generated_core1.rs"));
    }

    use super::chip;
    use chip::{CORE1_ALARM_IRQ, Rp2350Core1, enter_core1_safe_state};

    // The peripherals of the tasks of core 1, and the board source of core 1, which holds no
    // controlled pin and no stop: core 1 owns no output (SPH-MC-003).
    include!(concat!(env!("OUT_DIR"), "/task_peripherals_core1.rs"));
    include!(concat!(env!("OUT_DIR"), "/board_rp2350-pizero_core1.rs"));

    use core::cell::UnsafeCell;
    #[cfg(target_arch = "arm")]
    use hs_sophron_arch_armv8m::{
        ArmV8m as Arch, configure, disable_interrupts, start, take, trap_of,
    };
    #[cfg(target_arch = "riscv32")]
    use hs_sophron_arch_rv32::{Rv32 as Arch, configure, disable_interrupts, start, take, trap_of};
    use hs_sophron_shim_core::{CoreState, ShimCore, Trap};

    // The chip layer of core 1 serves each architecture of core 1 (SPH-CHIP-RP2350-023).
    type Shim = ShimCore<'static, 'static, Arch, Rp2350Core1>;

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

    /// A word of the kernel data of core 0, in SRAM0 to SRAM3, outside the domain of core 1.
    #[cfg(feature = "core1-write")]
    const CORE0_WORD: u32 = 0x2000_0100;

    /// The build variant that tests the domain of core 1: the privileged kernel of core 1 writes a
    /// word of core 0. The memory protection unit of core 1 permits the write, so only ACCESSCTRL
    /// stops it, and the write faults on core 1 (DEMO-RP2350-007).
    #[cfg(feature = "core1-write")]
    fn write_core0_memory() {
        let word = core::ptr::with_exposed_provenance_mut::<u32>(CORE0_WORD as usize);
        // SAFETY: the write is the test; ACCESSCTRL refuses it, so no memory of core 0 changes.
        unsafe { word.write_volatile(0xbad0_c0de) }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn sophron_reset() -> ! {
        let _: &[chip::InterruptLine] = SOPHRON_INTERRUPT_LINES;
        let _: &[u64] = &SOPHRON_HELD_PINS;
        let _: &[chip::ControlledPin] = SOPHRON_CONTROLLED_PINS;
        let _: &[chip::Stop] = SOPHRON_SAFE_STATE_STOPS;
        initialise_kernel_memory();
        configure();
        #[cfg(feature = "core1-write")]
        write_core0_memory();
        start(
            address_of(&__sophron_idle_stack_top),
            address_of(&__sophron_main_stack_top),
        )
    }

    /// One trap. The first trap is the system call of the idle context, which boots the shim core.
    fn handle(trap: Trap) {
        // SAFETY: the trap path is the only user of the shim core, and traps do not nest.
        let shim = unsafe { &mut *SHIM.0.get() };
        let Some(shim) = shim else {
            let Some(arch) = take() else { sophron_halt() };
            let _: &[&[u8]] = &SOPHRON_RESTART_RESETS;
            let _: &[chip::TaskPeripheral] = SOPHRON_TASK_PERIPHERALS;
            // SAFETY: the first trap is the only one that reaches this branch, so no other reference
            // to the state exists.
            let state = unsafe { &mut *STATE.0.get() };
            *shim = Some(ShimCore::boot(
                state,
                &generated::SOPHRON_TABLE,
                &SOPHRON_BOOT_AREAS,
                arch,
                Rp2350Core1::start(),
            ));
            return;
        };
        shim.trap(trap);
    }

    /// The trap of the ARMv8-M layer: the exception number.
    #[cfg(target_arch = "arm")]
    #[unsafe(no_mangle)]
    pub extern "C" fn sophron_trap(exception: u32) {
        handle(trap_of(exception, CORE1_ALARM_IRQ));
    }

    /// The trap of the RV32 layer: mcause, mstatus and the claimed interrupt.
    #[cfg(target_arch = "riscv32")]
    #[unsafe(no_mangle)]
    pub extern "C" fn sophron_trap(mcause: u32, mstatus: u32, irq: u32) {
        handle(trap_of(mcause, mstatus, irq, CORE1_ALARM_IRQ));
    }

    /// The safe state of core 1 stops core 1 only (SPH-MC-005, SPH-CHIP-RP2350-017).
    #[unsafe(no_mangle)]
    pub extern "C" fn sophron_halt() -> ! {
        disable_interrupts();
        // The secret regions of the table part of core 1 are zero in the safe state of a panic or a
        // fault of privileged code too (SPH-PORT-100).
        let secrets = hs_sophron_shim_core::secret_regions_of(&generated::SOPHRON_TABLE);
        hs_sophron_shim_core::apply_safe_state(&mut chip::Core1SecretClear, secrets.as_slice());
        enter_core1_safe_state()
    }

    #[panic_handler]
    fn on_panic(_info: &core::panic::PanicInfo<'_>) -> ! {
        sophron_halt()
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
