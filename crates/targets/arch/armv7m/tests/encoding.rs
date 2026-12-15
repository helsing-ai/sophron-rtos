// @relation(SPH-ARCH-V7M-001, SPH-ARCH-V7M-004, SPH-ARCH-V7M-005, SPH-ARCH-V7M-007, SPH-SHIM-030, SPH-SHIM-033, SPH-SHIM-034, SPH-SHIM-036, SPH-SHIM-037, SPH-ARCH-V7M-015, SPH-ARCH-V7M-006, SPH-CHIP-H7-023, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the region encoding, the fault classification and the exception frames.
#![allow(
    clippy::expect_used,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_arch_armv7m::{
    CONTROL_UNPRIVILEGED, CachePolicy, EXC_RETURN_NO_FP, EXC_RETURN_THREAD_PSP, FAULTING_RETURN,
    FIRST_FRAME_BYTES, FaultStatus, MpuRegion, Origin, SavedContext, XPSR_THUMB, classify,
    encode_region, encode_region_with, first_frame, origin_of,
};
use hs_sophron_table::{
    REGION_DEVICE, REGION_EXECUTE, REGION_READ, REGION_SHARED, REGION_WRITE, RegionEntry,
};
use hs_sophron_task::FaultKind;

fn region(base: u32, size: u32, attributes: u32) -> RegionEntry {
    RegionEntry {
        base,
        size,
        attributes,
    }
}

/// @relation(SPH-ARCH-V7M-005, SPH-SHIM-034, scope=function, role=Verifies)
#[test]
fn code_region_is_read_only_and_executable() {
    let encoded = encode_region(
        0,
        &region(0x0002_0000, 0x4000, REGION_READ | REGION_EXECUTE),
    );
    assert_eq!(
        encoded,
        Some(MpuRegion {
            rbar: 0x0002_0000 | (1 << 4),
            rasr: 1 | (13 << 1) | (0b010 << 24) | (1 << 17),
        })
    );
}

/// @relation(SPH-ARCH-V7M-005, SPH-SHIM-034, scope=function, role=Verifies)
#[test]
fn data_region_is_read_write_and_never_executable() {
    let encoded = encode_region(3, &region(0x2000_1000, 0x1000, REGION_READ | REGION_WRITE))
        .expect("encodes");
    assert_eq!(encoded.rbar, 0x2000_1000 | (1 << 4) | 3);
    assert_eq!((encoded.rasr >> 24) & 0b111, 0b011, "full access");
    assert_ne!(encoded.rasr & (1 << 28), 0, "execute never");
    assert_eq!((encoded.rasr >> 1) & 0x1F, 11, "4 KiB is 2^(11 + 1)");
}

/// @relation(SPH-ARCH-V7M-005, SPH-SHIM-034, scope=function, role=Verifies)
#[test]
fn peripheral_region_is_device_memory() {
    let encoded = encode_region(
        4,
        &region(
            0x4000_0000,
            0x1000,
            REGION_READ | REGION_WRITE | REGION_DEVICE,
        ),
    )
    .expect("encodes");
    assert_eq!(
        (encoded.rasr >> 16) & 0b11_1111,
        0b00_0101,
        "TEX 0, S 1, C 0, B 1"
    );
}

/// @relation(SPH-ARCH-V7M-005, SPH-SHIM-034, scope=function, role=Verifies)
#[test]
fn region_that_pmsav7_cannot_describe_is_refused() {
    let read = REGION_READ;
    assert_eq!(
        encode_region(0, &region(0x2000_0000, 48, read)),
        None,
        "not a power of two"
    );
    assert_eq!(
        encode_region(0, &region(0x2000_0000, 16, read)),
        None,
        "below 32 bytes"
    );
    assert_eq!(
        encode_region(0, &region(0x2000_0100, 0x1000, read)),
        None,
        "not aligned"
    );
    assert_eq!(
        encode_region(16, &region(0x2000_0000, 0x1000, read)),
        None,
        "slot 16"
    );
    assert_eq!(
        encode_region(0, &region(0x2000_0000, 0x1000, REGION_WRITE)),
        None,
        "write without read"
    );
}

/// @relation(SPH-ARCH-V7M-005, SPH-SHIM-034, scope=function, role=Verifies)
#[test]
fn a_region_without_unprivileged_access_is_privileged_only() {
    let encoded = encode_region(0, &region(0x2000_0000, 0x1000, 0)).expect("aligned");
    assert_eq!(
        encoded.rasr & (0b111 << 24),
        0b001 << 24,
        "AP 001: privileged access only"
    );
    assert_eq!(encoded.rasr & (1 << 28), 1 << 28, "execute never");
}

/// @relation(SPH-ARCH-V7M-004, SPH-SHIM-033, scope=function, role=Verifies)
#[test]
fn faults_of_a_task_have_a_kind_and_others_command_the_safe_state() {
    assert_eq!(
        classify(FaultStatus::MemManage, Origin::Task),
        Some(FaultKind::MemoryAccess)
    );
    assert_eq!(
        classify(FaultStatus::BusFault, Origin::Task),
        Some(FaultKind::MemoryAccess)
    );
    assert_eq!(
        classify(FaultStatus::UsageFault, Origin::Task),
        Some(FaultKind::IllegalInstruction)
    );
    assert_eq!(classify(FaultStatus::HardFault, Origin::Task), None);
    for status in [
        FaultStatus::MemManage,
        FaultStatus::BusFault,
        FaultStatus::UsageFault,
        FaultStatus::HardFault,
    ] {
        assert_eq!(classify(status, Origin::Privileged), None);
    }
}

/// @relation(SPH-ARCH-V7M-001, SPH-ARCH-V7M-004, SPH-SHIM-030, SPH-SHIM-033, scope=function, role=Verifies)
#[test]
fn only_thread_mode_on_the_process_stack_is_a_task_origin() {
    assert_eq!(origin_of(0xFFFF_FFFD), Origin::Task, "thread, PSP");
    assert_eq!(origin_of(0xFFFF_FFED), Origin::Task, "thread, PSP, FP");
    assert_eq!(origin_of(0xFFFF_FFF9), Origin::Privileged, "thread, MSP");
    assert_eq!(origin_of(0xFFFF_FFF1), Origin::Privileged, "handler");
    assert_eq!(origin_of(0xFFFF_FFE1), Origin::Privileged, "handler, FP");
}

/// @relation(SPH-ARCH-V7M-007, SPH-SHIM-036, SPH-SHIM-037, scope=function, role=Verifies)
#[test]
fn first_frame_starts_at_the_entry_with_zero_registers_and_a_faulting_return() {
    let frame = first_frame(0x0800_4001, 0);
    assert_eq!(frame[..5], [0; 5], "r0 to r3 and r12 are zero");
    assert_eq!(frame[5], FAULTING_RETURN, "a return from the entry faults");
    assert_eq!(frame[6], 0x0800_4000, "the return address has bit 0 clear");
    assert_eq!(frame[7], XPSR_THUMB, "Thumb state, no flags");
}

/// @relation(SPH-ARCH-V7M-007, SPH-SHIM-036, SPH-SHIM-037, scope=function, role=Verifies)
#[test]
fn first_context_puts_the_stack_pointer_at_the_first_frame() {
    let context = SavedContext::first(0x2000_0400);
    assert_eq!(context.psp, 0x2000_0400 - FIRST_FRAME_BYTES);
    assert_eq!(context.r4_r11, [0; 8]);
    assert_eq!(context.s16_s31, [0; 16]);
    assert_eq!(context.exc_return, EXC_RETURN_THREAD_PSP);
    assert_eq!(
        context.control, CONTROL_UNPRIVILEGED,
        "a task runs unprivileged"
    );
    assert_ne!(context.exc_return & EXC_RETURN_NO_FP, 0, "no FP state");
}

/// @relation(SPH-ARCH-V7M-005, SPH-SHIM-034, scope=function, role=Verifies)
#[test]
fn only_pmsav7_tables_are_accepted() {
    use hs_sophron_arch_armv7m::accepts_pmsav7;
    use hs_sophron_table::{MPU_BACKGROUND_DISABLED, MPU_PMSAV8};
    assert!(accepts_pmsav7(MPU_BACKGROUND_DISABLED));
    assert!(
        !accepts_pmsav7(MPU_BACKGROUND_DISABLED | MPU_PMSAV8),
        "a PMSAv8 plan is refused"
    );
    assert!(
        !accepts_pmsav7(0),
        "a plan with the default map enabled is refused"
    );
}

/// @relation(SPH-ARCH-V7M-007, SPH-SHIM-036, SPH-SHIM-037, scope=function, role=Verifies)
#[test]
fn the_start_kind_is_the_first_argument() {
    assert_eq!(
        first_frame(0x0800_4001, 0)[0],
        0,
        "the first start after boot"
    );
    let restart = first_frame(0x0800_4001, 1);
    assert_eq!(restart[0], 1, "a restart");
    assert_eq!(restart[1..5], [0; 4], "r1 to r3 and r12 stay zero");
}

/// @relation(SPH-ARCH-V7M-006, SPH-SHIM-035, scope=function, role=Verifies)
#[test]
fn a_shared_region_is_normal_memory_that_is_not_cached_and_is_shareable() {
    let encoded = encode_region(
        5,
        &region(
            0x2400_8000,
            0x400,
            REGION_READ | REGION_WRITE | REGION_SHARED,
        ),
    )
    .expect("encodes");
    assert_eq!(
        (encoded.rasr >> 16) & 0b11_1111,
        0b00_1100,
        "TEX 001, S 1, C 0, B 0: normal, not cached, shareable"
    );
    let cached =
        encode_region(5, &region(0x2400_8000, 0x400, REGION_READ | REGION_WRITE)).expect("encodes");
    assert_ne!(cached.rasr, encoded.rasr, "a task data region stays cached");
}

/// @relation(SPH-ARCH-V7M-015, scope=function, role=Verifies)
#[test]
fn a_task_region_is_write_through_by_default() {
    let data = region(0x2400_0000, 0x1000, REGION_READ | REGION_WRITE);
    let default = encode_region(1, &data).expect("encodes");
    let through = encode_region_with(1, &data, CachePolicy::WriteThrough).expect("encodes");
    assert_eq!(default, through);
    assert_eq!(
        (through.rasr >> 16) & 0b11_1111,
        0b00_0010,
        "TEX 000, S 0, C 1, B 0"
    );
}

/// @relation(SPH-ARCH-V7M-015, SPH-CHIP-H7-023, scope=function, role=Verifies)
#[test]
fn a_write_back_task_region_allocates_on_read_and_write() {
    let data = region(0x2400_0000, 0x1000, REGION_READ | REGION_WRITE);
    let back = encode_region_with(1, &data, CachePolicy::WriteBack).expect("encodes");
    assert_eq!(
        (back.rasr >> 16) & 0b11_1111,
        0b00_1011,
        "TEX 001, S 0, C 1, B 1"
    );
    let through = encode_region(1, &data).expect("encodes");
    assert_eq!(
        back.rasr & !(0b11_1111 << 16),
        through.rasr & !(0b11_1111 << 16),
        "the policy changes only the memory attributes"
    );
}

/// @relation(SPH-ARCH-V7M-015, SPH-ARCH-V7M-006, scope=function, role=Verifies)
#[test]
fn the_policy_does_not_change_a_shared_or_a_device_region() {
    for attributes in [
        REGION_READ | REGION_WRITE | REGION_SHARED,
        REGION_READ | REGION_WRITE | REGION_DEVICE,
    ] {
        let entry = region(0x3000_0000, 0x400, attributes);
        assert_eq!(
            encode_region_with(2, &entry, CachePolicy::WriteBack),
            encode_region(2, &entry),
            "{attributes:#x}"
        );
    }
}
