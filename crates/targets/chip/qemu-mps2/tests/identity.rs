// @relation(SPH-PORT-099, SPH-PORT-058, SPH-PORT-085, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the identity check and of the RAM declaration of the MPS2 machines.
#![allow(missing_docs, reason = "test code")]

use hs_sophron_chip_qemu_mps2::{TESTED_RAM, Variant, variant_of};

/// The CPUID and the SCC ID that QEMU gives for each machine name the machine.
/// @relation(SPH-PORT-099, SPH-PORT-058, scope=function, role=Verifies)
#[test]
fn each_served_machine_is_recognised() {
    assert_eq!(variant_of(0x410F_C240, 0x4104_3860), Some(Variant::An386));
    assert_eq!(variant_of(0x411F_C272, 0x4104_5000), Some(Variant::An500));
}

/// The revision and the variant of the processor, and the revision of the FPGA image, do not change
/// the machine.
/// @relation(SPH-PORT-099, scope=function, role=Verifies)
#[test]
fn a_revision_is_the_same_machine() {
    assert_eq!(variant_of(0x412F_C241, 0x4114_3861), Some(Variant::An386));
}

/// A processor or an FPGA image of another machine is not served: the Cortex-M3 machines mps2-an385
/// and mps2-an511, a Cortex-M4 with the AN500 image, and the AN524 image.
/// @relation(SPH-PORT-099, scope=function, role=Verifies)
#[test]
fn another_machine_is_refused() {
    assert_eq!(variant_of(0x410F_C231, 0x4104_3850), None);
    assert_eq!(variant_of(0x410F_C231, 0x4104_5110), None);
    assert_eq!(variant_of(0x410F_C240, 0x4104_5000), None);
    assert_eq!(variant_of(0x410F_D213, 0x4104_5240), None);
    assert_eq!(variant_of(0, 0), None);
    assert_eq!(variant_of(u32::MAX, u32::MAX), None);
}

/// The tested RAM is the RAM of the board declaration that holds the kernel data and the task data.
/// @relation(SPH-PORT-085, scope=function, role=Verifies)
#[test]
fn the_tested_ram_holds_the_kernel_and_task_data() {
    let [ram] = TESTED_RAM;
    assert_eq!((ram.base, ram.size), (0x2000_0000, 0x0040_0000));
    let kernel_data = 0x2000_0000_u32..0x2001_0000;
    let task_data = 0x2001_0000_u32..0x2002_0000;
    let inside = |r: core::ops::Range<u32>| r.start >= ram.base && r.end <= ram.base + ram.size;
    assert!(inside(kernel_data) && inside(task_data));
}
