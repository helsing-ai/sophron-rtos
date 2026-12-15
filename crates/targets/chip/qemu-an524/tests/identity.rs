// @relation(SPH-PORT-099, SPH-PORT-058, SPH-PORT-085, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the identity check and of the RAM declaration of mps3-an524.
#![allow(missing_docs, reason = "test code")]

use hs_sophron_chip_qemu_an524::{TESTED_RAM, is_an524};

/// The CPUID and the SCC ID that QEMU gives for mps3-an524 name the machine, also with another
/// revision.
/// @relation(SPH-PORT-099, SPH-PORT-058, scope=function, role=Verifies)
#[test]
fn the_served_machine_is_recognised() {
    assert!(is_an524(0x410F_D213, 0x4104_5240));
    assert!(is_an524(0x411F_D210, 0x4114_5241));
}

/// Another processor or FPGA image is refused: mps2-an505 and mps2-an521 have a Cortex-M33 with
/// another image, and the MPS2 machines another processor.
/// @relation(SPH-PORT-099, scope=function, role=Verifies)
#[test]
fn another_machine_is_refused() {
    assert!(!is_an524(0x410F_D213, 0x4104_5050));
    assert!(!is_an524(0x410F_D213, 0x4104_5210));
    assert!(!is_an524(0x410F_C240, 0x4104_5240));
    assert!(!is_an524(0, 0));
    assert!(!is_an524(u32::MAX, u32::MAX));
}

/// The tested RAM is the RAM of the board declaration that holds the kernel data and the task data.
/// @relation(SPH-PORT-085, scope=function, role=Verifies)
#[test]
fn the_tested_ram_holds_the_kernel_and_task_data() {
    let [ram] = TESTED_RAM;
    assert_eq!((ram.base, ram.size), (0x3000_0000, 0x0002_0000));
    let data = 0x3000_0000_u32..0x3002_0000;
    assert!(data.start >= ram.base && data.end <= ram.base + ram.size);
}
