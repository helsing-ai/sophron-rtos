// @relation(SPH-ARCH-V8M-006, SPH-ARCH-V8M-019, SPH-SHIM-034, SPH-SHIM-059, SPH-SHIM-070, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the PMSAv8 region encoding (HA-PANIC-EVIDENCE).

use crate::mpu::{
    ATTR_CODE_WRITE_THROUGH, CachePolicy, MpuRegion, encode_region, encode_region_with,
    holds_region, holds_region_with,
};
use hs_sophron_table::{REGION_EXECUTE, REGION_WRITE, RegionEntry};

/// For every region record, the encoding does not panic. An encoded region covers exactly the
/// record: the RBAR base is the record base, the RLAR limit is the last 32-byte granule of the
/// record, and the region is enabled. A record without execute access is never executable, and a
/// record without write access gives no write.
/// @relation(SPH-ARCH-V8M-006, SPH-SHIM-034, scope=function, role=Verifies)
#[kani::proof]
fn encoding_covers_exactly_the_record() {
    let region = RegionEntry {
        base: kani::any(),
        size: kani::any(),
        attributes: kani::any(),
    };
    let Some(encoded) = encode_region(&region) else {
        return;
    };
    let base = encoded.rbar & !0x1F;
    let limit = encoded.rlar & !0x1F;
    assert_eq!(base, region.base);
    assert_eq!(
        u64::from(limit) + 32,
        u64::from(region.base) + u64::from(region.size)
    );
    assert_eq!(encoded.rlar & 1, 1);
    let no_execute = region.attributes & REGION_EXECUTE == 0;
    if no_execute {
        assert_eq!(encoded.rbar & 1, 1);
    }
    let read_only = (encoded.rbar >> 2) & 1 == 1;
    let no_write = region.attributes & REGION_WRITE == 0;
    if no_write {
        assert!(
            read_only || (encoded.rbar >> 1) & 1 == 0,
            "no unprivileged write"
        );
    }
}

/// For every region record and every pair of register values, the comparison does not panic, and
/// it accepts exactly the registers that the layer writes.
/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[kani::proof]
fn read_back_accepts_only_the_written_registers() {
    let region = RegionEntry {
        base: kani::any(),
        size: kani::any(),
        attributes: kani::any(),
    };
    let read = MpuRegion {
        rbar: kani::any(),
        rlar: kani::any(),
    };
    let holds = holds_region(Some(&region), read);
    let Some(written) = encode_region(&region) else {
        assert!(!holds);
        return;
    };
    assert_eq!(holds, read == written);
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

/// For every region record, the write-through policy changes only the attribute index of a region
/// that is normal memory, executable and not writable, and gives it index 2; each other bit of RBAR
/// and RLAR, and each other region, keeps the encoding with no policy. The read-back accepts exactly
/// the registers that the layer writes with the policy (SPH-ARCH-V8M-019, SPH-SHIM-059).
/// @relation(SPH-ARCH-V8M-019, SPH-SHIM-059, scope=function, role=Verifies)
#[kani::proof]
fn the_cache_policy_changes_only_the_attribute_of_task_code() {
    use hs_sophron_table::REGION_DEVICE;
    let region = RegionEntry {
        base: kani::any(),
        size: kani::any(),
        attributes: kani::any(),
    };
    let plain = encode_region(&region);
    let through = encode_region_with(&region, CachePolicy::WriteThrough);
    let (Some(plain), Some(through)) = (plain, through) else {
        assert_eq!(plain.is_none(), through.is_none());
        return;
    };
    let attribute_bits: u32 = 0b111 << 1;
    assert_eq!(plain.rbar, through.rbar);
    assert_eq!(plain.rlar & !attribute_bits, through.rlar & !attribute_bits);
    let code = region.attributes & REGION_EXECUTE != 0
        && region.attributes & REGION_WRITE == 0
        && region.attributes & REGION_DEVICE == 0;
    if code {
        assert_eq!((through.rlar >> 1) & 0b111, ATTR_CODE_WRITE_THROUGH);
    } else {
        assert_eq!(plain, through);
    }
    let read = MpuRegion {
        rbar: kani::any(),
        rlar: kani::any(),
    };
    assert_eq!(
        holds_region_with(Some(&region), CachePolicy::WriteThrough, read),
        read == through
    );
    assert_eq!(holds_region(Some(&region), read), read == plain);
}
