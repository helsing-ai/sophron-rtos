// @relation(SPH-LIB-DEV-005, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// The Fix2 bit reader is total: for any payload, bit offset, and width within
/// its documented bound, a read that runs past the end of the payload yields
/// `None` rather than indexing out of bounds, and no shift or accumulation
/// overflows. This is the property the declared-covariance-length path depends
/// on — a corrupt length must not become an out-of-bounds read.
/// @relation(SPH-LIB-DEV-005, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(9)]
fn dronecan_gnss_scalar_no_panic() {
    let payload: [u8; 8] = kani::any();
    let bit_offset: usize = kani::any();
    let bits: u8 = kani::any();
    // The documented contract of the reader. The offset bound spans well past
    // any reachable one (the reassembler caps a payload at 128 bytes) while
    // still exercising reads that fall off the end.
    kani::assume((1..=64).contains(&bits));
    kani::assume(bit_offset <= 4096);
    let _ = scalar_at(&payload, bit_offset, bits);
    let _ = signed_at(&payload, bit_offset, bits);
}
