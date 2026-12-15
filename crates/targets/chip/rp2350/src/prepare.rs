// @relation(SPH-PORT-095, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The memory preparation of the chip layer (SPH-PORT-095), for the Cortex-M33 cores and for the
//! Hazard3 cores. The SRAM of the RP2350 needs no preparation before the first stack use, so each
//! preparation only returns.

/// Returns at once: the memory that the kernel uses is ready for each access width after a reset.
// SAFETY: the function is complete assembly; it uses no stack, reads no memory and changes no
// register. The instruction is the return of the architecture of the core that builds it.
#[unsafe(no_mangle)]
#[unsafe(naked)]
pub extern "C" fn sophron_prepare_memory() {
    #[cfg(target_arch = "arm")]
    core::arch::naked_asm!("bx lr");
    #[cfg(target_arch = "riscv32")]
    core::arch::naked_asm!("ret");
}
