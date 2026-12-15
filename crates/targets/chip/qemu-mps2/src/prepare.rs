// @relation(SPH-PORT-095, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The memory preparation of the chip layer (SPH-PORT-095). The memory of this chip needs no
//! preparation before the first stack use, so the preparation only returns.

/// Returns at once: the memory that the kernel uses is ready for each access width after a reset.
// SAFETY: the function is complete assembly; it uses no stack, reads no memory and changes no
// register.
#[unsafe(no_mangle)]
#[unsafe(naked)]
pub extern "C" fn sophron_prepare_memory() {
    core::arch::naked_asm!("bx lr")
}
