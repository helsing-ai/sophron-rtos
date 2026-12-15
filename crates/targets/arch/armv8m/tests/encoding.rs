// @relation(SPH-ARCH-V8M-006, SPH-SHIM-034, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the PMSAv8 region encoding (SPH-ARCH-V8M-006), against the register layouts of the ARMv8-M
//! Architecture Reference Manual: RBAR holds the base, SH in bits 3 and 4, AP in bits 1 and 2 and
//! XN in bit 0; RLAR holds the limit, the attribute index in bits 1 to 3 and EN in bit 0.
#![allow(
    clippy::expect_used,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_arch_armv8m::{
    ATTR_DEVICE, ATTR_NORMAL, MAIR0, MpuRegion, accepts_pmsav8, encode_region,
};
use hs_sophron_table::{
    MPU_BACKGROUND_DISABLED, MPU_PMSAV8, REGION_DEVICE, REGION_EXECUTE, REGION_READ, REGION_WRITE,
    RegionEntry,
};

fn region(base: u32, size: u32, attributes: u32) -> RegionEntry {
    RegionEntry {
        base,
        size,
        attributes,
    }
}

/// AP: bit 2 set means read only, bit 1 set means unprivileged access.
const AP_UNPRIV_READ_WRITE: u32 = 0b01 << 1;
const AP_UNPRIV_READ_ONLY: u32 = 0b11 << 1;
const AP_PRIV_READ_WRITE: u32 = 0b00 << 1;
const XN: u32 = 1;
const EN: u32 = 1;

/// @relation(SPH-ARCH-V8M-006, SPH-SHIM-034, scope=function, role=Verifies)
#[test]
fn code_region_is_read_only_and_executable() {
    let encoded = encode_region(&region(
        0x0004_0000,
        0x0000_2620,
        REGION_READ | REGION_EXECUTE,
    ))
    .expect("a 32-byte multiple");
    assert_eq!(
        encoded,
        MpuRegion {
            rbar: 0x0004_0000 | AP_UNPRIV_READ_ONLY,
            rlar: (0x0004_2620 - 32) | (ATTR_NORMAL << 1) | EN,
        }
    );
}

/// @relation(SPH-ARCH-V8M-006, SPH-SHIM-034, scope=function, role=Verifies)
#[test]
fn data_region_is_read_write_and_never_executable() {
    let encoded = encode_region(&region(
        0x3001_0000,
        0x0000_0860,
        REGION_READ | REGION_WRITE,
    ))
    .expect("a 32-byte multiple");
    assert_eq!(encoded.rbar, 0x3001_0000 | AP_UNPRIV_READ_WRITE | XN);
    assert_eq!(
        encoded.rlar & !0x1F,
        0x3001_0860 - 32,
        "the limit is the last granule"
    );
    assert_eq!(encoded.rlar & 0x1F, (ATTR_NORMAL << 1) | EN);
}

/// @relation(SPH-ARCH-V8M-006, SPH-SHIM-034, SPH-ARCH-V8M-007, SPH-SHIM-035, scope=function, role=Verifies)
#[test]
fn peripheral_region_is_device_memory() {
    let encoded = encode_region(&region(
        0x5130_3000,
        0x1000,
        REGION_READ | REGION_WRITE | REGION_DEVICE,
    ))
    .expect("aligned");
    assert_eq!(encoded.rbar & 0x1F, AP_UNPRIV_READ_WRITE | XN);
    assert_eq!((encoded.rlar >> 1) & 0b111, ATTR_DEVICE);
    assert_eq!(
        MAIR0 & 0xFF,
        0x44,
        "attribute 0: normal memory, non-cacheable"
    );
    assert_eq!((MAIR0 >> 8) & 0xFF, 0x00, "attribute 1: device-nGnRnE");
}

/// @relation(SPH-ARCH-V8M-006, SPH-SHIM-034, scope=function, role=Verifies)
#[test]
fn a_region_without_unprivileged_access_is_privileged_only() {
    let encoded = encode_region(&region(0x3000_0000, 64, 0)).expect("aligned");
    assert_eq!(encoded.rbar & 0x7, AP_PRIV_READ_WRITE | XN);
}

/// @relation(SPH-ARCH-V8M-006, SPH-SHIM-034, scope=function, role=Verifies)
#[test]
fn region_that_pmsav8_cannot_describe_is_refused() {
    let readable = REGION_READ;
    assert!(
        encode_region(&region(0x3000_0010, 64, readable)).is_none(),
        "base off a granule"
    );
    assert!(
        encode_region(&region(0x3000_0000, 48, readable)).is_none(),
        "size off a granule"
    );
    assert!(
        encode_region(&region(0x3000_0000, 0, readable)).is_none(),
        "an empty region"
    );
    assert!(
        encode_region(&region(0xFFFF_FFE0, 64, readable)).is_none(),
        "a region past the top of the address space"
    );
    assert!(
        encode_region(&region(0x3000_0000, 64, REGION_WRITE)).is_none(),
        "write without read"
    );
    assert!(
        encode_region(&region(0xFFFF_FFE0, 32, readable)).is_some(),
        "the top granule"
    );
}

/// @relation(SPH-ARCH-V8M-006, SPH-SHIM-034, scope=function, role=Verifies)
#[test]
fn only_pmsav8_tables_are_accepted() {
    assert!(accepts_pmsav8(MPU_BACKGROUND_DISABLED | MPU_PMSAV8));
    assert!(
        !accepts_pmsav8(MPU_BACKGROUND_DISABLED),
        "a PMSAv7 plan is refused"
    );
    assert!(
        !accepts_pmsav8(MPU_PMSAV8),
        "a plan with the default map enabled is refused"
    );
}

/// @relation(SPH-ARCH-V8M-005, SPH-SHIM-033, scope=function, role=Verifies)
#[test]
fn faults_of_a_task_have_a_kind_and_others_command_the_safe_state() {
    use hs_sophron_arch_armv8m::{FaultStatus, Origin, classify};
    use hs_sophron_task::FaultKind;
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
        Some(FaultKind::IllegalInstruction),
        "a stack limit violation is a UsageFault of the task"
    );
    assert_eq!(
        classify(FaultStatus::SecureFault, Origin::Task),
        None,
        "the safe state"
    );
    assert_eq!(classify(FaultStatus::HardFault, Origin::Task), None);
    for status in [
        FaultStatus::MemManage,
        FaultStatus::UsageFault,
        FaultStatus::SecureFault,
    ] {
        assert_eq!(classify(status, Origin::Privileged), None);
    }
}

/// @relation(SPH-ARCH-V8M-001, SPH-ARCH-V8M-002, SPH-SHIM-034, SPH-SHIM-030, scope=function, role=Verifies)
#[test]
fn exception_returns_are_secure_and_tasks_are_thread_mode_on_the_process_stack() {
    use hs_sophron_arch_armv8m::{EXC_RETURN_THREAD_PSP, Origin, origin_of};
    let secure = (1 << 6) | (1 << 5) | 1;
    assert_eq!(
        EXC_RETURN_THREAD_PSP & secure,
        secure,
        "S, DCRS and ES are set"
    );
    assert_eq!(EXC_RETURN_THREAD_PSP, 0xFFFF_FF7D);
    assert_eq!(origin_of(0xFFFF_FF7D), Origin::Task, "thread, PSP");
    assert_eq!(origin_of(0xFFFF_FF6D), Origin::Task, "thread, PSP, FP");
    assert_eq!(origin_of(0xFFFF_FF79), Origin::Privileged, "thread, MSP");
    assert_eq!(origin_of(0xFFFF_FF71), Origin::Privileged, "handler");
}

/// @relation(SPH-ARCH-V8M-009, SPH-ARCH-V8M-008, SPH-SHIM-038, SPH-SHIM-036, SPH-SHIM-037, scope=function, role=Verifies)
#[test]
fn first_context_sets_the_stack_limit_to_the_stack_base() {
    use hs_sophron_arch_armv8m::{
        CONTROL_UNPRIVILEGED, FIRST_FRAME_BYTES, SavedContext, first_frame,
    };
    let context = SavedContext::first(0x3001_0000, 0x3001_0400);
    assert_eq!(context.psplim, 0x3001_0000);
    assert_eq!(context.psp, 0x3001_0400 - FIRST_FRAME_BYTES);
    assert_eq!(context.control, CONTROL_UNPRIVILEGED);
    assert_eq!(context.r4_r11, [0; 8]);
    assert_eq!(first_frame(0x0004_0001, 0)[6], 0x0004_0000);
}

/// @relation(SPH-ARCH-V8M-011, SPH-SHIM-040, scope=function, role=Verifies)
#[test]
fn supervisor_call_and_interrupts_are_traps() {
    use hs_sophron_arch_armv8m::{EXCEPTION_IRQ0, EXCEPTION_SVCALL, EntryStatus, trap_for};
    use hs_sophron_shim_core::Trap;
    assert_eq!(
        trap_for(EXCEPTION_SVCALL, EntryStatus::NONE, 5),
        Trap::Syscall
    );
    assert_eq!(
        trap_for(EXCEPTION_IRQ0 + 5, EntryStatus::NONE, 5),
        Trap::Alarm
    );
    assert_eq!(
        trap_for(EXCEPTION_IRQ0 + 33, EntryStatus::NONE, 5),
        Trap::Interrupt(33)
    );
    assert_eq!(
        trap_for(2, EntryStatus::NONE, 5),
        Trap::Nmi,
        "the NMI that the NMI entry passes from a task (SPH-ARCH-V8M-026)"
    );
    assert_eq!(
        trap_for(7, EntryStatus::NONE, 5),
        Trap::PrivilegedFault,
        "SecureFault does not reach the trap"
    );
}

/// @relation(SPH-ARCH-V8M-008, SPH-SHIM-036, SPH-SHIM-037, scope=function, role=Verifies)
#[test]
fn the_start_kind_is_the_first_argument() {
    use hs_sophron_arch_armv8m::first_frame;
    assert_eq!(
        first_frame(0x0004_0001, 0)[0],
        0,
        "the first start after boot"
    );
    let restart = first_frame(0x0004_0001, 1);
    assert_eq!(restart[0], 1, "a restart");
    assert_eq!(restart[1..5], [0; 4], "r1 to r3 and r12 stay zero");
}
