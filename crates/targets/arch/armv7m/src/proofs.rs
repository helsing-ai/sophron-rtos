// @relation(SPH-ARCH-V7M-005, SPH-SHIM-034, SPH-SHIM-059, SPH-SHIM-070, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the region encoding (HA-PANIC-EVIDENCE).

use crate::mpu::{CachePolicy, MpuRegion, encode_region, encode_region_with, holds_region};
use hs_sophron_table::{REGION_EXECUTE, REGION_WRITE, RegionEntry};

/// For every region record and slot, the encoding does not panic. An encoded region covers exactly
/// the record: the RBAR base is the record base, the size field gives the record size, and the
/// region is enabled. A record without execute access is never executable.
/// @relation(SPH-ARCH-V7M-005, SPH-SHIM-034, scope=function, role=Verifies)
#[kani::proof]
fn encoding_covers_exactly_the_record() {
    let region = RegionEntry {
        base: kani::any(),
        size: kani::any(),
        attributes: kani::any(),
    };
    let slot: u8 = kani::any();
    let Some(encoded) = encode_region(slot, &region) else {
        return;
    };
    assert_eq!(encoded.rbar & !0x1F, region.base);
    assert_eq!(encoded.rbar & 0xF, u32::from(slot));
    let size_field = (encoded.rasr >> 1) & 0x1F;
    assert_eq!(1u64 << (size_field + 1), u64::from(region.size));
    assert_eq!(encoded.rasr & 1, 1);
    let no_execute = region.attributes & REGION_EXECUTE == 0;
    if no_execute {
        assert_ne!(encoded.rasr & (1 << 28), 0);
    }
    let ap = (encoded.rasr >> 24) & 0b111;
    let no_write = region.attributes & REGION_WRITE == 0;
    if no_write {
        assert_ne!(ap, 0b011, "a read-only record gives no unprivileged write");
    }
}

/// For every region record, slot and policy, the comparison does not panic, accepts the registers
/// that the layer writes as the processor reads them back (RBAR without VALID), and refuses each
/// other RASR value.
/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[kani::proof]
fn read_back_accepts_only_the_written_registers() {
    let region = RegionEntry {
        base: kani::any(),
        size: kani::any(),
        attributes: kani::any(),
    };
    let slot: u8 = kani::any();
    let policy = if kani::any() {
        CachePolicy::WriteThrough
    } else {
        CachePolicy::WriteBack
    };
    let read = MpuRegion {
        rbar: kani::any(),
        rasr: kani::any(),
    };
    let holds = holds_region(slot, Some(&region), policy, read);
    let Some(written) = encode_region_with(slot, &region, policy) else {
        assert!(!holds);
        return;
    };
    let as_read = MpuRegion {
        rbar: written.rbar & !(1 << 4),
        rasr: written.rasr,
    };
    assert!(holds_region(slot, Some(&region), policy, as_read));
    if read.rasr != written.rasr {
        assert!(!holds);
    }
}

/// For every exception number, debug event word and imprecise state, the trap decision does not
/// panic. An imprecise BusFault turns each trap that is not a privileged fault or the non-maskable
/// interrupt into a memory access fault of the task; with the non-maskable interrupt it gives a
/// privileged fault, and it changes no privileged fault. A DebugMonitor exception is a task fault
/// only for a breakpoint and no other debug event (SPH-SHIM-070).
/// @relation(SPH-SHIM-070, scope=function, role=Verifies)
#[kani::proof]
fn the_trap_of_a_task_fault_is_never_privileged_by_mistake() {
    use crate::trap::{DFSR_BKPT, DFSR_EVENTS, EXCEPTION_DEBUGMONITOR, EntryStatus, trap_for};
    use hs_sophron_shim_core::Trap;
    use hs_sophron_task::FaultKind;
    let exception: u32 = kani::any();
    let dfsr: u32 = kani::any();
    let alarm: u8 = kani::any();
    let quiet = trap_for(
        exception,
        EntryStatus {
            imprecise: false,
            dfsr,
        },
        alarm,
    );
    let pending = trap_for(
        exception,
        EntryStatus {
            imprecise: true,
            dfsr,
        },
        alarm,
    );
    if quiet == Trap::PrivilegedFault || quiet == Trap::Nmi {
        assert_eq!(pending, Trap::PrivilegedFault);
    } else {
        assert_eq!(pending, Trap::TaskFault(Some(FaultKind::MemoryAccess)));
    }
    if exception == EXCEPTION_DEBUGMONITOR {
        let breakpoint = dfsr & DFSR_EVENTS == DFSR_BKPT;
        if breakpoint {
            assert_eq!(quiet, Trap::TaskFault(Some(FaultKind::IllegalInstruction)));
        } else {
            assert_eq!(quiet, Trap::PrivilegedFault);
        }
    }
}
