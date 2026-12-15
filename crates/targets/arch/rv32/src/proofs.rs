// @relation(SPH-ARCH-RV32-005, SPH-ARCH-RV32-004, SPH-SHIM-034, SPH-SHIM-059, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the PMP encoding and the trap classification (HA-PANIC-EVIDENCE).

use crate::pmp::{BitOrder, GRANULE_BITS, PmpRead, decode_napot, encode_region, holds_regions};
use crate::trap::{Mode, exception_trap, mode_of};
use hs_sophron_shim_core::Trap;
use hs_sophron_table::{REGION_EXECUTE, REGION_READ, REGION_WRITE, RegionEntry};

/// For every region record and each bit order, the encoding does not panic. An encoded region
/// describes exactly the record, and grants no access that the record does not grant.
/// @relation(SPH-ARCH-RV32-005, SPH-SHIM-034, scope=function, role=Verifies)
#[kani::proof]
fn encoding_covers_exactly_the_record() {
    let region = RegionEntry {
        base: kani::any(),
        size: kani::any(),
        attributes: kani::any(),
    };
    let order = if kani::any() {
        BitOrder::Standard
    } else {
        BitOrder::ReadExecuteSwapped
    };
    let Some(encoded) = encode_region(&region, order) else {
        return;
    };
    let (base, size) = decode_napot(encoded.address);
    assert_eq!(base, u64::from(region.base));
    assert_eq!(size, u64::from(region.size));
    assert_eq!(encoded.config & 0b1000_0000, 0, "never locked");
    assert_eq!((encoded.config >> 3) & 0b11, 0b11, "NAPOT");
    let (read_bit, execute_bit) = if order == BitOrder::Standard {
        (1, 4)
    } else {
        (4, 1)
    };
    let granted = |bit: u8| encoded.config & bit != 0;
    assert_eq!(granted(read_bit), region.attributes & REGION_READ != 0);
    assert_eq!(granted(2), region.attributes & REGION_WRITE != 0);
    assert_eq!(
        granted(execute_bit),
        region.attributes & REGION_EXECUTE != 0
    );
}

/// For every mcause and mstatus, a trap from machine mode is never given to the shim core as a task
/// trap, and a trap from user mode is a system call only for an `ecall` from user mode.
/// @relation(SPH-ARCH-RV32-004, SPH-ARCH-RV32-009, scope=function, role=Verifies)
#[kani::proof]
fn a_trap_from_machine_mode_is_privileged() {
    let mcause: u32 = kani::any();
    let mstatus: u32 = kani::any();
    let trap = exception_trap(mcause, mstatus);
    if mode_of(mstatus) == Mode::Machine {
        assert_eq!(trap, Trap::PrivilegedFault);
    }
    if trap == Trap::Syscall {
        assert_eq!(mcause, 8);
    }
}

/// For one region record and every register value, the comparison does not panic, and it accepts
/// the registers only when slot 0 holds the encoding of the record above its granule bits.
/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[kani::proof]
fn read_back_accepts_only_the_encoded_region() {
    let region = RegionEntry {
        base: kani::any(),
        size: kani::any(),
        attributes: kani::any(),
    };
    let read = PmpRead {
        config: kani::any(),
        address: kani::any(),
    };
    let holds = holds_regions(&[region], BitOrder::ReadExecuteSwapped, &read);
    let Some(encoded) = encode_region(&region, BitOrder::ReadExecuteSwapped) else {
        assert!(!holds);
        return;
    };
    if holds {
        let [config0, _] = read.config;
        assert_eq!(config0 & 0xFF, u32::from(encoded.config));
        assert_eq!(
            read.address[0] & !GRANULE_BITS,
            encoded.address & !GRANULE_BITS
        );
    }
}
