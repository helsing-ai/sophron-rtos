// @relation(SPH-ARCH-V8M-013, SPH-ARCH-V8M-014, SPH-ARCH-V8M-017, SPH-ARCH-V8M-018, SPH-ARCH-V8M-020, SPH-ARCH-V8M-024, SPH-ARCH-V8M-025, SPH-SHIM-044, SPH-SHIM-045, SPH-ARCH-V8M-021, SPH-SHIM-056, SPH-SHIM-071, SPH-SHIM-070, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The coprocessor access and the processor state that the layer writes before the first trap
//! (SPH-ARCH-V8M-013, SPH-ARCH-V8M-014, SPH-ARCH-V8M-017, SPH-ARCH-V8M-018, SPH-ARCH-V8M-020,
//! SPH-ARCH-V8M-024), and the check of the Security Extension in the reset entry
//! (SPH-ARCH-V8M-025). The values are here for the host tests; the register writes are in the target
//! build only.

/// CPACR of the soft-float variant: no access to any coprocessor or to the floating-point unit, for
/// privileged and for unprivileged code. The variant uses no coprocessor, and a boot ROM can leave
/// one open to unprivileged code (SPH-ARCH-V8M-013, SPH-SHIM-044).
pub const CPACR_SOFT_FLOAT: u32 = 0;

/// CPACR.CP10 and CPACR.CP11, bits 20 to 23: full access to the floating-point unit for privileged
/// and unprivileged code (ARMv8-M Architecture Reference Manual, D1.2.25).
const CPACR_FPU_FULL: u32 = 0b1111 << 20;

/// CPACR of the hard-float variant: full access to the floating-point unit, and no access to each
/// other coprocessor (SPH-ARCH-V8M-018, SPH-SHIM-044).
pub const CPACR_HARD_FLOAT: u32 = CPACR_FPU_FULL;

/// The CPACR value of the variant that the floating-point ABI of the target selects
/// (SPH-ARCH-ARM-001).
#[cfg(not(target_abi = "eabihf"))]
pub const CPACR_VALUE: u32 = CPACR_SOFT_FLOAT;
/// The CPACR value of the variant that the floating-point ABI of the target selects
/// (SPH-ARCH-ARM-001).
#[cfg(target_abi = "eabihf")]
pub const CPACR_VALUE: u32 = CPACR_HARD_FLOAT;

/// FPCCR.ASPEN (bit 31): the processor sets CONTROL.FPCA on the first floating-point instruction,
/// and stacks the floating-point state at each exception entry from a context with FPCA set (ARMv8-M
/// Architecture Reference Manual, D1.2.97).
const FPCCR_ASPEN: u32 = 1 << 31;

/// FPCCR of the hard-float variant: ASPEN set; LSPEN clear, so no lazy stacking; TS clear, so no
/// push of s16 to s31 onto the task stack (SPH-ARCH-V8M-017).
pub const FPCCR_VALUE: u32 = FPCCR_ASPEN;

/// NSACR: no coprocessor for the Non-secure state, which runs no code (SPH-ARCH-V8M-001).
pub const NSACR_VALUE: u32 = 0;

/// The number of NVIC_ICER, NVIC_ICPR and NVIC_ITNS words of ARMv8-M Mainline: 16 words of 32
/// interrupts.
pub const NVIC_WORDS: u32 = 16;

/// The word written to each NVIC_ITNS register: each interrupt targets Secure state
/// (SPH-ARCH-V8M-020).
pub const ITNS_VALUE: u32 = 0;

/// SCR: SLEEPONEXIT, SLEEPDEEP and SLEEPDEEPS clear, so the WFI of the idle enters Sleep mode, and a
/// return to the idle does not sleep (SPH-ARCH-V8M-024).
pub const SCR_VALUE: u32 = 0;

/// ID_PFR1.Security, bits 7 to 4: zero when the processor has no Security Extension (ARMv8-M
/// Architecture Reference Manual, D1.2.92).
pub const ID_PFR1_SECURITY: u32 = 0xF << 4;

/// Tells whether the value `id_pfr1` of ID_PFR1 shows the Security Extension. The reset entry stops
/// when it does not (SPH-ARCH-V8M-025). The reset entry makes the same test in assembly, before it
/// has a stack; this function states the decision for the host tests.
pub fn has_security_extension(id_pfr1: u32) -> bool {
    id_pfr1 & ID_PFR1_SECURITY != 0
}

/// ICSR.PENDSTCLR (bit 25): a write of 1 clears the pending state of SysTick (Armv8-M Architecture
/// Reference Manual, D1.2.135).
pub const ICSR_PENDSTCLR: u32 = 1 << 25;
/// ICSR.PENDSVCLR (bit 27): a write of 1 clears the pending state of PendSV.
pub const ICSR_PENDSVCLR: u32 = 1 << 27;
/// SHCSR.USGFAULTPENDED (bit 12): UsageFault is pending (Armv8-M Architecture Reference Manual,
/// D1.2.219).
pub const SHCSR_USGFAULTPENDED: u32 = 1 << 12;
/// SHCSR.MEMFAULTPENDED (bit 13): MemManage is pending.
pub const SHCSR_MEMFAULTPENDED: u32 = 1 << 13;
/// SHCSR.BUSFAULTPENDED (bit 14): BusFault is pending.
pub const SHCSR_BUSFAULTPENDED: u32 = 1 << 14;
/// SHCSR.SVCALLPENDED (bit 15): SVCall is pending.
pub const SHCSR_SVCALLPENDED: u32 = 1 << 15;

/// The processor state that replaces the state that earlier code left (SPH-ARCH-V8M-014).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EarlierState {
    /// MSPLIM: zero, which checks nothing.
    pub msplim: u32,
    /// PSPLIM: zero, which checks nothing until the first task context sets it.
    pub psplim: u32,
    /// PRIMASK: zero, so that the traps can be taken.
    pub primask: u32,
    /// BASEPRI: zero, so that no priority is masked.
    pub basepri: u32,
    /// FAULTMASK: zero, so that the exceptions other than the NMI can be taken.
    pub faultmask: u32,
    /// SYST_CSR: zero, so that the SysTick timer of earlier code stops.
    pub syst_csr: u32,
    /// ICSR: PENDSTCLR and PENDSVCLR, so that a SysTick or PendSV that earlier code left pending is
    /// not taken through the kernel vector table.
    pub icsr: u32,
    /// The pending bits of SHCSR that the layer clears: SVCall, MemManage, BusFault and UsageFault.
    pub shcsr_pended: u32,
    /// The word written to each NVIC_ICER and NVIC_ICPR register.
    pub clear: u32,
}

/// The values of [`EarlierState`] (SPH-ARCH-V8M-014).
pub const EARLIER_STATE: EarlierState = EarlierState {
    msplim: 0,
    psplim: 0,
    primask: 0,
    basepri: 0,
    faultmask: 0,
    syst_csr: 0,
    icsr: ICSR_PENDSTCLR | ICSR_PENDSVCLR,
    shcsr_pended: SHCSR_SVCALLPENDED
        | SHCSR_MEMFAULTPENDED
        | SHCSR_BUSFAULTPENDED
        | SHCSR_USGFAULTPENDED,
    clear: u32::MAX,
};

/// CCR.USERSETMPEND: unprivileged code may write STIR and set any interrupt pending.
pub const CCR_USERSETMPEND: u32 = 1 << 1;
/// CCR.STKALIGN and CCR.DIV_0_TRP: 8-byte stack alignment on exception entry, and a trap on a
/// division by zero.
const CCR_STKALIGN_DIV0: u32 = (1 << 9) | (1 << 4);

/// Gives the CCR value that the layer writes before the first trap, from the value `left` that
/// earlier code left: USERSETMPEND zero, so that no task can set an interrupt pending through STIR
/// (SPH-SHIM-071), STKALIGN and DIV_0_TRP set, and each other bit as it was. A boot ROM or an earlier
/// image can leave USERSETMPEND set, so the layer writes it and does not keep it.
pub fn ccr_value(left: u32) -> u32 {
    (left & !CCR_USERSETMPEND) | CCR_STKALIGN_DIV0
}

/// DEMCR.MON_EN: the DebugMonitor exception is enabled.
const DEMCR_MON_EN: u32 = 1 << 16;
/// DEMCR.MON_PEND, MON_STEP and MON_REQ: a pending DebugMonitor request, a step after each
/// instruction, and the semaphore of a monitor program.
const DEMCR_MON_CLEAR: u32 = (1 << 17) | (1 << 18) | (1 << 19);
/// DEMCR.SDME: the DebugMonitor targets Secure state, and Secure self-hosted debug is permitted.
const DEMCR_SDME: u32 = 1 << 20;

/// Gives the DEMCR value that the layer writes before the first trap, from the value `left` that
/// earlier code left: the DebugMonitor enabled, with no pending request, no step and no semaphore,
/// and each other bit as it was. A breakpoint instruction with no debugger attached is then a
/// DebugMonitor exception, which the fault entry gives to the task that executed it (SPH-SHIM-070).
/// Gives `None` when DEMCR.SDME reads 0: the DebugMonitor then targets the Non-secure state, which
/// runs no code (SPH-ARCH-V8M-001), so the layer leaves DEMCR as it is, and a breakpoint escalates
/// to HardFault, which halts (SPH-AC-073).
pub fn demcr_value(left: u32) -> Option<u32> {
    if left & DEMCR_SDME == 0 {
        return None;
    }
    Some((left & !DEMCR_MON_CLEAR) | DEMCR_MON_EN)
}

/// A write to one word of a bank of NVIC registers: the byte offset of the word from the first
/// register of the bank, and the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NvicWrite {
    /// The byte offset from the first register of the bank, for example from NVIC_ICPR0.
    pub offset: u32,
    /// The value: one bit set, for interrupt `irq mod 32`.
    pub value: u32,
}

/// Gives the write to NVIC_ICPR that clears the pending state of interrupt `irq` and of no other
/// interrupt (SPH-ARCH-V8M-021). A bit of zero in NVIC_ICPR changes nothing.
pub fn clear_pending_write(irq: u8) -> NvicWrite {
    let offset = u32::from(irq >> 5).saturating_mul(4);
    let value = 1_u32.checked_shl(u32::from(irq & 31)).unwrap_or(0);
    NvicWrite { offset, value }
}
