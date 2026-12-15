// @relation(SPH-CHIP-AN524-001, SPH-CHIP-AN524-003, SPH-CHIP-AN524-004, SPH-PORT-078, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the time arithmetic and the peripheral access of the chip layer for mps3-an524.
#![allow(missing_docs, reason = "test code")]

use hs_sophron_chip_qemu_an524::{
    ALARM_IRQ, Clock, PpcAccess, TICKS_PER_US, alarm_ticks, ppc_access,
};
use hs_sophron_table::{REGION_DEVICE, REGION_EXECUTE, REGION_READ, REGION_WRITE, RegionEntry};

/// @relation(SPH-CHIP-AN524-001, scope=function, role=Verifies)
#[test]
fn time_base_is_the_32_mhz_dual_timer_on_interrupt_5() {
    assert_eq!(TICKS_PER_US, 32);
    assert_eq!(ALARM_IRQ, 5);
    let mut clock = Clock::START;
    assert_eq!(clock.update(u32::MAX), 0);
    assert_eq!(clock.update(u32::MAX - 32_000), 1_000);
    let before = clock.update(10);
    let after = clock.update(u32::MAX - 21);
    assert_eq!(after - before, 1, "32 ticks across the wrap is 1 us");
    assert_eq!(alarm_ticks(1_000, 1_002), 64);
    assert_eq!(alarm_ticks(1_000, 1_000), 1, "an alarm now fires at once");
}

fn device(base: u32, size: u32) -> RegionEntry {
    RegionEntry {
        base,
        size,
        attributes: REGION_READ | REGION_WRITE | REGION_DEVICE,
    }
}

/// @relation(SPH-CHIP-AN524-003, scope=function, role=Verifies)
#[test]
fn only_the_ports_of_owned_peripherals_are_opened() {
    let uart0 = device(0x4130_3000, 0x1000);
    let code = RegionEntry {
        base: 0x0004_0000,
        size: 0x1000,
        attributes: REGION_READ | REGION_EXECUTE,
    };
    let access = ppc_access(&[code, uart0]);
    assert_eq!(
        access,
        PpcAccess { apb_exp2: 1 << 3 },
        "UART0 is port 3 of the expansion APB PPC 2"
    );
    let uart1 = device(0x4130_4000, 0x1000);
    assert_eq!(ppc_access(&[uart0, uart1]).apb_exp2, (1 << 3) | (1 << 4));
    let secure_uart0 = device(0x5130_3000, 0x1000);
    assert_eq!(
        ppc_access(&[secure_uart0]).apb_exp2,
        1 << 3,
        "the Secure alias of UART0 opens the same port"
    );
}

/// @relation(SPH-CHIP-AN524-003, scope=function, role=Verifies)
#[test]
fn a_device_region_outside_the_known_ports_opens_nothing() {
    let unknown = device(0x4140_0000, 0x1000);
    assert_eq!(ppc_access(&[unknown]), PpcAccess::NONE);
    let part = device(0x4130_3800, 0x100);
    assert_eq!(
        ppc_access(&[part]).apb_exp2,
        1 << 3,
        "a region inside the frame of a port opens that port"
    );
    let spanning = device(0x4130_2000, 0x2000);
    assert_eq!(
        ppc_access(&[spanning]),
        PpcAccess::NONE,
        "a region that is not inside one port opens nothing"
    );
}

/// The emulated machine holds no unique ID, so the chip layer gives none.
/// @relation(SPH-CHIP-AN524-004, SPH-PORT-078, scope=function, role=Verifies)
#[test]
fn mps3_an524_gives_no_device_id() {
    assert_eq!(hs_sophron_chip_qemu_an524::DEVICE_ID, None);
}
