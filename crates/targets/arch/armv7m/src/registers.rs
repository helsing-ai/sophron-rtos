// @relation(SPH-ARCH-V7M-005, SPH-ARCH-V7M-010, SPH-ARCH-V7M-014, SPH-SHIM-034, SPH-SHIM-040, SPH-SHIM-057, SPH-SHIM-070, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The system control registers that the architecture layer writes. Each address is from the
//! ARMv7-M Architecture Reference Manual, chapter B3, and each register is a constant that the
//! compiler checks (SPH-SHIM-057).

use hs_sophron_register::{Register, RegisterAreas, RegisterArray};

/// The register areas of ARMv7-M.
pub(crate) struct Areas;

// SAFETY: the system control space, 0xE000_E000 to 0xE000_EFFF, holds the memory-mapped registers of
// the processor and no Rust allocation (ARMv7-M Architecture Reference Manual, section B3.2).
#[allow(unsafe_code)]
unsafe impl RegisterAreas for Areas {
    #[allow(
        clippy::single_range_in_vec_init,
        reason = "a list of register areas that holds one area"
    )]
    const AREAS: &'static [core::ops::Range<usize>] = &[0xE000_E000..0xE000_F000];
}

/// The base of the system control space.
const SCS: usize = 0xE000_E000;

/// Gives the word register at `OFFSET` of the system control space (SPH-SHIM-057).
const fn scs<const OFFSET: usize>() -> Register<u32> {
    Register::new::<Areas, SCS, OFFSET>()
}

/// ICTR: bits 0 to 3 give the number of device interrupts in groups of 32.
pub const ICTR: Register<u32> = scs::<0x004>();
/// CPUID: the implementer, the variant, the architecture, the part number and the revision of the
/// processor.
pub const CPUID: Register<u32> = scs::<0xD00>();
/// MPU_TYPE: bits 8 to 15 give the number of regions.
pub const MPU_TYPE: Register<u32> = scs::<0xD90>();
/// MPU_CTRL: ENABLE, HFNMIENA and PRIVDEFENA.
pub const MPU_CTRL: Register<u32> = scs::<0xD94>();
/// MPU_RNR: the region number that MPU_RASR addresses.
pub const MPU_RNR: Register<u32> = scs::<0xD98>();
/// MPU_RBAR: the region base address.
pub const MPU_RBAR: Register<u32> = scs::<0xD9C>();
/// MPU_RASR: the region attributes and size.
pub const MPU_RASR: Register<u32> = scs::<0xDA0>();
/// MPU_CTRL value: the MPU is enabled, and privileged code keeps the default memory map. The
/// default map is disabled for unprivileged code (SPH-ARCH-V7M-005).
pub const MPU_ENABLE_PRIVDEFENA: u32 = 0b101;

/// SHCSR: the enable bits of MemManage, BusFault and UsageFault, and the pending bit of SVCall.
pub const SHCSR: Register<u32> = scs::<0xD24>();
/// The address of SHCSR, for the exit of the trap entry, which reads it in assembly.
pub const SHCSR_ADDRESS: usize = SCS + 0xD24;
/// SHCSR value: MemManage, BusFault and UsageFault are enabled.
pub const SHCSR_FAULTS_ENABLED: u32 = (1 << 16) | (1 << 17) | (1 << 18);
/// CFSR: the MemManage, BusFault and UsageFault status. A write of 1 clears a bit.
pub const CFSR: Register<u32> = scs::<0xD28>();
/// DFSR: the debug events. A write of 1 clears a bit.
pub const DFSR: Register<u32> = scs::<0xD30>();
/// DEMCR: the DebugMonitor control, the vector catch and the trace enable.
pub const DEMCR: Register<u32> = scs::<0xDFC>();
/// SHPR1 to SHPR3: the priority bytes of the system handlers 4 to 15.
pub const SHPR: RegisterArray<u32> = RegisterArray::new::<Areas, SCS, 0xD18, 4, 3>();
/// SCR: SLEEPONEXIT, SLEEPDEEP and SEVONPEND (ARMv7-M Architecture Reference Manual, B3.2.7).
pub const SCR: Register<u32> = scs::<0xD10>();
/// CCR: STKALIGN, DIV_0_TRP, UNALIGN_TRP and USERSETMPEND.
pub const CCR: Register<u32> = scs::<0xD14>();
/// The address of CCR, for the injected read, which writes it in assembly (SPH-ARCH-V7M-022).
pub const CCR_ADDRESS: usize = SCS + 0xD14;
/// CCR.BFHFNMIGN (bit 8): code at a requested priority below 0 ignores a precise data bus fault of a
/// load or a store (ARMv7-M Architecture Reference Manual, B3.2.8).
pub const CCR_BFHFNMIGN: u32 = 1 << 8;
/// CPACR: the access of each coprocessor and of the floating-point unit.
pub const CPACR: Register<u32> = scs::<0xD88>();
/// FPCCR: automatic and lazy floating-point state preservation.
pub const FPCCR: Register<u32> = scs::<0xF34>();
/// FPCCR value: ASPEN set, LSPEN clear. The hardware saves s0 to s15 at the exception entry, with
/// the privilege of the task, and never later (SPH-ARCH-V7M-003).
pub const FPCCR_ASPEN_NO_LAZY: u32 = 1 << 31;

/// NVIC_ISER0 to NVIC_ISER7: write 1 to enable interrupt n.
pub const NVIC_ISER: RegisterArray<u32> = RegisterArray::new::<Areas, SCS, 0x100, 4, 8>();
/// NVIC_ICER0 to NVIC_ICER7: write 1 to disable interrupt n.
pub const NVIC_ICER: RegisterArray<u32> = RegisterArray::new::<Areas, SCS, 0x180, 4, 8>();
/// NVIC_ISPR0 to NVIC_ISPR7: write 1 to set the pending state of interrupt n.
pub const NVIC_ISPR: RegisterArray<u32> = RegisterArray::new::<Areas, SCS, 0x200, 4, 8>();
/// NVIC_ICPR0 to NVIC_ICPR7: write 1 to clear the pending state of interrupt n.
pub const NVIC_ICPR: RegisterArray<u32> = RegisterArray::new::<Areas, SCS, 0x280, 4, 8>();
/// NVIC_IPR0 to NVIC_IPR59: one priority byte for each interrupt, four in each word.
pub const NVIC_IPR: RegisterArray<u32> = RegisterArray::new::<Areas, SCS, 0x400, 4, 60>();
/// SYST_CSR: the control and status of the SysTick timer.
pub const SYST_CSR: Register<u32> = scs::<0x010>();
/// ICSR: the pending state of NMI, PendSV and SysTick.
pub const ICSR: Register<u32> = scs::<0xD04>();
/// VTOR: the base of the vector table.
pub const VTOR: Register<u32> = scs::<0xD08>();
/// AIRCR: the application interrupt and reset control register.
pub const AIRCR: Register<u32> = scs::<0xD0C>();
/// AIRCR value: the key 0x05FA and SYSRESETREQ, which resets the processor and the system.
pub const AIRCR_SYSRESETREQ: u32 = 0x05FA_0004;
/// CLIDR: the cache levels and the kind of each level 1 cache.
pub const CLIDR: Register<u32> = scs::<0xD78>();
/// CCSIDR: the geometry of the cache that CSSELR selects.
pub const CCSIDR: Register<u32> = scs::<0xD80>();
/// CSSELR: selects the cache that CCSIDR describes; zero is the level 1 data cache.
pub const CSSELR: Register<u32> = scs::<0xD84>();
/// ICIALLU: a write invalidates the whole instruction cache.
pub const ICIALLU: Register<u32> = scs::<0xF50>();
/// DCISW: a write invalidates one line of the data cache by set and way.
pub const DCISW: Register<u32> = scs::<0xF60>();

/// The priority of each trap: SVCall and every device interrupt (SPH-ARCH-V7M-010).
pub const TRAP_PRIORITY: u8 = 0x80;
/// The priority of MemManage, BusFault and UsageFault: above each trap (SPH-ARCH-V7M-010).
pub const FAULT_PRIORITY: u8 = 0x40;
