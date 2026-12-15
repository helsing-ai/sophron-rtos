// @relation(SPH-ARCH-V7M-012, SPH-ARCH-V7M-013, SPH-ARCH-V7M-018, SPH-SHIM-044, SPH-SHIM-045, SPH-ARCH-V7M-016, SPH-SHIM-056, SPH-SHIM-071, SPH-SHIM-070, SPH-ARCH-V7M-021, SPH-ARCH-V7M-022, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The coprocessor access and the processor state that the layer writes before the first trap
//! (SPH-ARCH-V7M-012, SPH-ARCH-V7M-013, SPH-ARCH-V7M-018). The values are here for the host tests; the register writes
//! are in the target build only.

/// CPACR: full access to CP10 and CP11, the floating-point unit of the hard-float variant
/// (SPH-ARCH-ARM-001), and no access to any other coprocessor (SPH-SHIM-044).
pub const CPACR_VALUE: u32 = 0b1111 << 20;

/// The number of NVIC_ICER and NVIC_ICPR words of ARMv7-M: 8 words of 32 interrupts.
pub const NVIC_WORDS: u32 = 8;

/// ICSR.PENDSTCLR (bit 25): a write of 1 clears the pending state of SysTick (ARMv7-M Architecture
/// Reference Manual, B3.2.4).
pub const ICSR_PENDSTCLR: u32 = 1 << 25;
/// ICSR.PENDSVCLR (bit 27): a write of 1 clears the pending state of PendSV.
pub const ICSR_PENDSVCLR: u32 = 1 << 27;

/// SHCSR.MEMFAULTPENDED (bit 13): MemManage is pending (ARMv7-M Architecture Reference Manual,
/// B3.2.13).
pub const SHCSR_MEMFAULTPENDED: u32 = 1 << 13;
/// SHCSR.BUSFAULTPENDED (bit 14): BusFault is pending.
pub const SHCSR_BUSFAULTPENDED: u32 = 1 << 14;
/// SHCSR.USGFAULTPENDED (bit 12): UsageFault is pending.
pub const SHCSR_USGFAULTPENDED: u32 = 1 << 12;
/// SHCSR.SVCALLPENDED (bit 15): SVCall is pending.
pub const SHCSR_SVCALLPENDED: u32 = 1 << 15;

/// The processor state that replaces the state that earlier code left (SPH-ARCH-V7M-013,
/// SPH-ARCH-V7M-018).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EarlierState {
    /// PRIMASK: zero, so that the traps can be taken.
    pub primask: u32,
    /// BASEPRI: zero, so that no priority is masked. A bootloader that masks interrupts by priority
    /// can leave a value that masks the traps.
    pub basepri: u32,
    /// FAULTMASK: zero, so that the exceptions other than the NMI can be taken.
    pub faultmask: u32,
    /// SYST_CSR: zero, so that the SysTick timer of earlier code stops.
    pub syst_csr: u32,
    /// ICSR: PENDSTCLR and PENDSVCLR, so that a SysTick or PendSV that earlier code left pending is
    /// not taken through the kernel vector table. NVIC_ICPR does not clear a system exception.
    pub icsr: u32,
    /// The pending bits of SHCSR that the layer clears: SVCall, MemManage, BusFault and UsageFault,
    /// which NVIC_ICPR does not clear.
    pub shcsr_pended: u32,
    /// The word written to each NVIC_ICER and NVIC_ICPR register.
    pub clear: u32,
}

/// The values of [`EarlierState`] (SPH-ARCH-V7M-013, SPH-ARCH-V7M-018).
pub const EARLIER_STATE: EarlierState = EarlierState {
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

/// SCR: SLEEPONEXIT, SLEEPDEEP and SEVONPEND clear, so the WFI of the idle enters Sleep mode, and a
/// return to the idle does not sleep (SPH-ARCH-V7M-021).
pub const SCR_VALUE: u32 = 0;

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

/// Gives the DEMCR value that the layer writes before the first trap, from the value `left` that
/// earlier code left: the DebugMonitor enabled, with no pending request, no step and no semaphore,
/// and each other bit as it was. A breakpoint instruction with no debugger attached is then a
/// DebugMonitor exception, which the fault entry gives to the task that executed it, and not an
/// escalation to HardFault, which halts (SPH-SHIM-070).
pub fn demcr_value(left: u32) -> u32 {
    (left & !DEMCR_MON_CLEAR) | DEMCR_MON_EN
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

/// CFSR bits 15:8, BFSR: the BusFault status, with BFARVALID in bit 15 (ARMv7-M Architecture
/// Reference Manual, B3.2.15).
pub const CFSR_BFSR: u32 = 0xFF << 8;

/// Gives the bits of the BusFault status that the injected read set: each bit of BFSR in CFSR that
/// is set in `after` and clear in `before` (SPH-ARCH-V7M-022). The processor records a bus fault that
/// BFHFNMIGN ignores, and a write of these bits clears them, so that a later fault is classified from
/// its own status. A bit that earlier code set stays as it was.
pub fn bus_fault_status_set(before: u32, after: u32) -> u32 {
    after & !before & CFSR_BFSR
}

/// Tells whether each address of an injected read is a multiple of 4 (SPH-ARCH-V7M-022). With
/// FAULTMASK set, a fault that CCR.BFHFNMIGN does not ignore, such as a UsageFault of an unaligned
/// access, locks up the processor, so the operation makes no access when this is false.
pub fn injection_aligned(enable: u32, address: u32, disable: u32) -> bool {
    enable.is_multiple_of(4) && address.is_multiple_of(4) && disable.is_multiple_of(4)
}

/// Gives the write to NVIC_ICPR that clears the pending state of interrupt `irq` and of no other
/// interrupt (SPH-ARCH-V7M-016). A bit of zero in NVIC_ICPR changes nothing.
pub fn clear_pending_write(irq: u8) -> NvicWrite {
    let offset = u32::from(irq >> 5).saturating_mul(4);
    let value = 1_u32.checked_shl(u32::from(irq & 31)).unwrap_or(0);
    NvicWrite { offset, value }
}
